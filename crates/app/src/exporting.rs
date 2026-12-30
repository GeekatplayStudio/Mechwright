//! The Export window: which format, which parts, in how many files. The
//! last choice is kept, and Ctrl+E writes the same files again.

use std::path::{Path, PathBuf};

use eframe::egui::{self, RichText, Ui};
use egui_phosphor::regular as icon;
use gp_kernel::TriMesh;
use gp_kernel::export::{self, FORMATS, Format};
use gp_kernel::step::Exact;
use serde::{Deserialize, Serialize};

use crate::app::{App, ToastKind};
use crate::i18n::{tr, trf};

/// The choice that is not a mesh format: a whole Bambu Studio project.
pub const BAMBU: &str = "bambu";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Files {
    One,
    PerPart,
    PerColour,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    /// A file extension, or `BAMBU`.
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

    /// A project holds all the parts, so it is always one file.
    fn files(&self) -> Files {
        if self.format == BAMBU { Files::One } else { self.files }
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
            let (ext, name) = if choice.format == BAMBU { ("3mf", format!("{stem} - Bambu Studio.3mf")) } else { (choice.format().extension(), format!("{stem}.{}", choice.format().extension())) };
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
    let ids = choice.selected.then(|| app.selection.clone());
    let Some((meshes, finishes, broken)) = app.export_ready(ids) else { return };
    let refs: Vec<(String, &TriMesh)> = meshes.iter().map(|(n, m)| (n.clone(), m)).collect();
    if choice.format == BAMBU {
        match crate::bambu::export(&refs, &finishes, target) {
            Ok(written) => {
                keep(app, choice, target);
                let mut names = written.filaments.clone();
                names.dedup();
                app.toast(trf("toast-bambu-done", &[&written.printer, &written.filaments.len(), &names.join(", ")]), ToastKind::Good);
            }
            Err(e) => app.fail(trf("toast-bambu-failed", &[&e])),
        }
        return;
    }
    let exacts = exacts(app, choice.selected);
    let result = make(choice, &refs, &finishes, &exacts, &app.stem(), target);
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

fn keep(app: &mut App, choice: &Choice, target: &Path) {
    app.settings.export = choice.clone();
    app.exported_to = Some((target.to_owned(), choice.clone()));
}

/// Which of the exported parts are still plain round shapes, in the order of
/// the meshes: a part that could not be built has none.
pub fn exacts(app: &App, selected: bool) -> Vec<Option<Exact>> {
    let ids: Vec<_> = if selected { app.selection.clone() } else { app.doc.parts.iter().filter(|p| crate::print::is_printed(p)).map(|p| p.id).collect() };
    let built = ids.iter().filter(|id| app.scene.built(**id).is_some_and(|b| b.solid.is_ok()));
    built.filter_map(|id| app.doc.part(*id)).map(|p| gp_kernel::step::exact(p, app.doc.pose(p))).collect()
}

/// Write to `target`, a file or a folder. Returns how many files there are.
fn make(choice: &Choice, parts: &[(String, &TriMesh)], finishes: &[export::Finish], exacts: &[Option<Exact>], stem: &str, target: &Path) -> gp_kernel::Result<usize> {
    let format = choice.format();
    let files = match choice.files() {
        Files::One => {
            export::write_atomic(target, &export::bytes_exact(format, parts, finishes, exacts)?)?;
            return Ok(1);
        }
        Files::PerPart => export::part_files(format, parts, finishes, exacts)?,
        Files::PerColour => export::colour_files(format, parts, finishes, &export::colour_groups(parts, finishes), exacts)?,
    };
    if choice.zip {
        export::write_atomic(target, &export::pack_bytes(&files)?)?;
    } else {
        for (name, bytes) in &files {
            let file: PathBuf = target.join(format!("{}_{name}", export::safe_name(stem)));
            export::write_atomic(&file, bytes)?;
        }
    }
    Ok(files.len())
}

/// What a format is called and what it is good for.
fn format_name(id: &str) -> (String, String) {
    if id == BAMBU { (tr("format-bambu-name"), tr("format-bambu")) } else { (id.to_uppercase(), tr(&format!("format-{id}"))) }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let Some(mut choice) = app.export_form.clone() else { return };
    let skin = app.skin.clone();
    let printed = app.doc.parts.iter().filter(|p| crate::print::is_printed(p)).count();
    let picked = app.selection.len();
    choice.selected &= picked > 0;
    let (mut open, mut go, mut cancel) = (true, false, false);
    egui::Window::new(format!("{}  {}", icon::EXPORT, tr("export-title"))).id(egui::Id::unique("export-window")).default_pos(app.dialog_pos()).frame(skin.window()).collapsible(false).resizable(false).open(&mut open).show(ui.ctx(), |ui| crate::access::kept(ui, "export", |ui| crate::access::tall(ui, |ui| {
        ui.set_width(360.0f32.min(ui.ctx().content_rect().width() - 60.0));
        let head = |ui: &mut Ui, key: &str| ui.label(RichText::new(tr(key)).color(skin.muted));
        let label = ui
            .horizontal(|ui| {
                let label = head(ui, "export-format").id;
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| crate::ui::help_button(ui, "exporting"));
                label
            })
            .inner;
        crate::access::start(ui);
        egui::ComboBox::from_id_salt("export-format")
            .width(ui.available_width() - 8.0)
            .selected_text(format_name(&choice.format).0)
            .show_ui(ui, |ui| {
                let bambu = app.slicers.iter().any(|s| s.project);
                let list = FORMATS.iter().map(|f| f.1).take(1).chain(bambu.then_some(BAMBU)).chain(FORMATS.iter().map(|f| f.1).skip(1));
                for id in list {
                    let (name, about) = format_name(id);
                    ui.selectable_value(&mut choice.format, id.to_owned(), name).on_hover_text(about);
                }
            })
            .response
            .labelled_by(label);
        ui.add(egui::Label::new(RichText::new(format_name(&choice.format).1).color(skin.muted).small()).wrap());
        ui.add_space(6.0);
        head(ui, "export-what");
        ui.radio_value(&mut choice.selected, false, trf("export-all", &[&printed])).on_hover_text(tr("export-all-hint"));
        ui.add_enabled_ui(picked > 0, |ui| {
            ui.radio_value(&mut choice.selected, true, trf("export-selected", &[&picked])).on_disabled_hover_text(tr("why-select-any"));
        });
        ui.add_space(6.0);
        head(ui, "export-files");
        let single = choice.format == BAMBU;
        ui.radio_value(&mut choice.files, Files::One, tr("export-one"));
        for (files, key) in [(Files::PerPart, "export-per-part"), (Files::PerColour, "export-per-colour")] {
            ui.add_enabled_ui(!single, |ui| {
                ui.radio_value(&mut choice.files, files, tr(key)).on_hover_text(tr(&format!("{key}-hint"))).on_disabled_hover_text(tr("why-one-project"));
            });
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
        ui.horizontal(|ui| {
            let why = (printed == 0 && !choice.selected).then(|| tr("why-no-parts"));
            ui.add_enabled_ui(why.is_none(), |ui| {
                go = crate::ui::primary_button(ui, &skin, &tr("file-export")).on_disabled_hover_text(why.unwrap_or_default()).clicked();
            });
            cancel = ui.button(tr("action-cancel")).clicked();
        });
        ui.add(egui::Label::new(RichText::new(tr("export-again-note")).color(skin.muted).small()).wrap());
    })));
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
