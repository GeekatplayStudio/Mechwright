//! The Materials step: what the design is made of, as filaments. A filament
//! is a colour and a material, as on a spool. A click gives it to what is
//! selected; changing one changes everything made of it.

use eframe::egui::{self, Color32, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};
use egui_phosphor::regular as icon;
use gp_kernel::materials;
use gp_kernel::scene::{Id, Part};

use crate::app::{App, ToastKind};
use crate::i18n::{tr, trf};
use crate::skin::Skin;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filament {
    pub color: [u8; 3],
    /// The id of its material. Without one it is what the printer has in it.
    pub material: Option<String>,
}

#[derive(Default)]
pub struct State {
    /// The one shown below the list, when the selection does not say.
    chosen: Option<Filament>,
    /// Made here and given to nothing yet.
    fresh: Vec<Filament>,
}

fn of(part: &Part) -> Filament {
    Filament { color: part.color, material: part.material.clone() }
}

impl Filament {
    /// The name of its material.
    fn name(&self, printer: &App) -> String {
        match &self.material {
            Some(id) => materials::find(id).map_or_else(|| id.clone(), |m| m.name.clone()),
            None => trf("stress-material-usual", &[&materials::find(&printer.settings.print.material).map_or_else(|| tr("material-none"), |m| m.name.clone())]),
        }
    }
}

/// Every filament of the design with the number of parts made of it, and
/// then those that were made here and wait.
pub fn list(app: &App) -> Vec<(Filament, usize)> {
    let mut all: Vec<(Filament, usize)> = Vec::new();
    for part in app.doc.parts.iter().filter(|p| p.shape.is_printed()) {
        let own = of(part);
        match all.iter_mut().find(|f| f.0 == own) {
            Some(f) => f.1 += 1,
            None => all.push((own, 1)),
        }
    }
    for f in &app.filaments.fresh {
        if !all.iter().any(|a| a.0 == *f) {
            all.push((f.clone(), 0));
        }
    }
    all
}

/// The filament of everything selected, if it is one.
fn of_selection(app: &App) -> Option<Filament> {
    let mut all = app.selection.iter().filter_map(|id| app.doc.part(*id)).filter(|p| p.shape.is_printed()).map(of);
    let first = all.next()?;
    all.all(|f| f == first).then_some(first)
}

/// The one that is lit in the list.
fn chosen(app: &App) -> Option<Filament> {
    if app.selection.is_empty() { app.filaments.chosen.clone().filter(|c| list(app).iter().any(|f| f.0 == *c)) } else { of_selection(app) }
}

/// Parts that are selected and can be given another filament.
fn open(app: &App) -> Vec<Id> {
    app.selection.iter().copied().filter(|id| app.doc.part(*id).is_some_and(|p| p.shape.is_printed() && !p.locked)).collect()
}

/// Give a filament to what is selected.
pub fn give(app: &mut App, filament: &Filament) {
    app.filaments.chosen = Some(filament.clone());
    if app.selection.is_empty() {
        return;
    }
    let ids = open(app);
    if ids.is_empty() {
        let bought = app.selection.iter().all(|id| app.doc.part(*id).is_some_and(|p| !p.shape.is_printed()));
        app.toast(tr(if bought { "filament-not-printed" } else { "why-locked" }), ToastKind::Info);
        return;
    }
    for p in app.doc.parts.iter_mut().filter(|p| ids.contains(&p.id)) {
        p.color = filament.color;
        p.material.clone_from(&filament.material);
    }
}

/// Change a filament, and with it all that is made of it.
fn change(app: &mut App, from: &Filament, to: Filament) {
    for p in app.doc.parts.iter_mut().filter(|p| p.shape.is_printed() && of(p) == *from) {
        p.color = to.color;
        p.material.clone_from(&to.material);
    }
    for f in app.filaments.fresh.iter_mut().filter(|f| *f == from) {
        f.clone_from(&to);
    }
    app.filaments.chosen = Some(to);
}

/// A new one in a colour that is not there yet.
fn make(app: &mut App) {
    let used = list(app);
    let color = gp_kernel::scene::PALETTE.into_iter().find(|c| !used.iter().any(|f| f.0.color == *c)).unwrap_or(gp_kernel::export::Finish::GREY);
    let material = of_selection(app).or_else(|| app.filaments.chosen.clone()).and_then(|f| f.material).or_else(|| Some(app.settings.print.material.clone()));
    let new = Filament { color, material };
    app.filaments.fresh.retain(|f| used.iter().any(|u| u.0 == *f && u.1 == 0));
    app.filaments.fresh.push(new.clone());
    give(app, &new);
}

/// A row: the colour, the material, and how much is made of it.
fn row(app: &App, ui: &mut Ui, skin: &Skin, filament: &Filament, count: usize, on: bool) -> egui::Response {
    let high = skin.sized(32.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), high), Sense::click());
    let (name, made) = (filament.name(app), if count == 0 { tr("filament-unused") } else { trf("filament-parts", &[&count]) });
    let hex = hex(filament.color);
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, format!("{name}, {hex}, {made}")));
    let painter = ui.painter();
    if on {
        painter.rect_filled(rect, skin.radius, skin.tint());
    } else if response.hovered() {
        painter.rect_filled(rect, skin.radius, skin.hover);
    }
    let side = skin.sized(18.0);
    let swatch = egui::Rect::from_center_size(rect.left_center() + Vec2::new(8.0 + side / 2.0, 0.0), Vec2::splat(side));
    let [r, g, b] = filament.color;
    painter.rect(swatch, 4.0, Color32::from_rgb(r, g, b), Stroke::new(1.0, skin.border), StrokeKind::Outside);
    let small = skin.font(12.0);
    let tail = painter.layout_no_wrap(made, small, skin.muted);
    let left = swatch.right() + 10.0;
    let mut job = egui::text::LayoutJob::simple_singleline(name, skin.font(skin.text_size), if on { skin.accent_2 } else { skin.text });
    job.wrap = egui::text::TextWrapping::truncate_at_width((rect.right() - 16.0 - tail.size().x - left).max(20.0));
    let words = painter.layout_job(job);
    painter.galley(egui::pos2(left, rect.center().y - words.size().y / 2.0), words, skin.text);
    painter.galley(egui::pos2(rect.right() - 8.0 - tail.size().x, rect.center().y - tail.size().y / 2.0), tail, skin.muted);
    response.on_hover_text(format!("{hex}\n{}", tr("filament-row-hint")))
}

fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

pub fn panel(app: &mut App, ui: &mut Ui) {
    let skin = app.skin.clone();
    let about = |ui: &mut Ui, key: &str| {
        ui.add(egui::Label::new(RichText::new(tr(key)).color(skin.muted)).wrap());
    };
    about(ui, if app.selection.is_empty() { "filaments-select" } else { "filaments-give" });
    ui.add_space(4.0);
    ui.spacing_mut().item_spacing.y = 2.0;
    let now = chosen(app);
    let mut take = None;
    for (filament, count) in list(app) {
        if row(app, ui, &skin, &filament, count, now.as_ref() == Some(&filament)).clicked() {
            take = Some(filament);
        }
    }
    if let Some(filament) = take {
        give(app, &filament);
    }
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if ui.button(format!("{}  {}", icon::PLUS, tr("filament-new"))).on_hover_text(tr("filament-new-hint")).clicked() {
            make(app);
        }
        if ui.button(tr("print-material")).on_hover_text(tr("print-material-about")).clicked() {
            crate::forms::open(app, "print-material");
        }
    });
    let Some(now) = chosen(app) else { return };
    ui.add_space(8.0);
    ui.separator();
    ui.spacing_mut().item_spacing.y = 6.0;
    one(app, ui, &now);
}

/// The chosen filament: its colour, its material, and what that stands.
fn one(app: &mut App, ui: &mut Ui, now: &Filament) {
    let skin = app.skin.clone();
    let count = list(app).iter().find(|f| f.0 == *now).map_or(0, |f| f.1);
    let mut new = now.clone();
    egui::Grid::new("filament").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        crate::panels::row(ui, &tr("props-colour"), |ui| {
        let swatch = ui.color_edit_button_srgb(&mut new.color).on_hover_text(tr("filament-colour-hint"));
        swatch.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ColorWell, true, tr("props-colour")));
        ui.label(RichText::new(hex(new.color)).monospace().color(skin.muted));
        });
    crate::panels::row(ui, &tr("form-material"), |ui| {
        egui::ComboBox::from_id_salt("filament-material").width(ui.available_width() - 8.0).truncate().selected_text(now.name(app)).show_ui(ui, |ui| {
            ui.selectable_value(&mut new.material, None, Filament { color: now.color, material: None }.name(app)).on_hover_text(tr("print-material-hint"));
            for m in materials::library() {
                let hint = crate::measure!("{:.0} MPa · {:.2} g/cm³\n{}", m.tensile_strength_mpa, m.density_g_cm3, m.good_for.join(", "));
                ui.selectable_value(&mut new.material, Some(m.id.clone()), &m.name).on_hover_text(hint);
            }
        });
        });
        if let Some(m) = now.material.as_deref().and_then(materials::find) {
            facts(ui, m);
        }
    });
    if count > 1 {
        ui.label(RichText::new(trf("filament-changes", &[&count])).color(skin.muted).small());
    }
    match now.material.as_deref().and_then(materials::find) {
        Some(m) if !m.notes.is_empty() => drop(ui.add(egui::Label::new(RichText::new(&m.notes).weak().small()).wrap())),
        Some(_) => {}
        None => {
            let usual = materials::find(&app.settings.print.material).map_or_else(String::new, |m| m.name.clone());
            ui.add(egui::Label::new(RichText::new(trf("filament-none", &[&usual])).color(skin.muted).small()).wrap());
        }
    }
    if new != *now {
        change(app, now, new);
    }
}

/// What a material holds and stands.
fn facts(ui: &mut Ui, m: &materials::Material) {
    let mut line = |key: &str, value: String| {
        crate::panels::row(ui, &tr(key), |ui| {
            ui.label(RichText::new(value).monospace());
        });
    };
    line("material-holds", crate::measure!("{:.0} MPa", m.tensile_strength_mpa));
    line("material-stiff", crate::measure!("{:.0} MPa", m.tensile_modulus_mpa));
    if let Some(t) = m.heat_deflection_c {
        line("material-heat", format!("{t:.0} °C"));
    }
}

/// The line in Properties that says what the parts are made of.
pub fn line(app: &mut App, ui: &mut Ui, ids: &[Id]) {
    let mut all = ids.iter().filter_map(|id| app.doc.part(*id)).filter(|p| p.shape.is_printed()).map(|p| p.material.clone());
    let Some(first) = all.next() else { return };
    let name = if all.all(|m| m == first) { Filament { color: [0; 3], material: first }.name(app) } else { crate::panels::DASH.to_owned() };
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("form-material")).weak());
        let words = format!("{name}   {}", icon::CARET_RIGHT);
        if ui.button(words).on_hover_text(tr("material-go")).clicked() {
            crate::flow::go(app, crate::flow::Step::Materials);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::tests::Bench;

    fn filament(color: [u8; 3], material: &str) -> Filament {
        Filament { color, material: Some(material.into()) }
    }

    #[test]
    fn a_click_gives_it_and_a_change_goes_to_all_of_it() {
        let mut b = Bench::new("filaments");
        b.boxes(3);
        let ids: Vec<Id> = b.app.doc.parts.iter().map(|p| p.id).collect();
        let black = filament([20, 20, 20], "petg");
        // Nothing selected: it is only looked at.
        give(&mut b.app, &black);
        assert!(b.app.doc.parts.iter().all(|p| p.material.is_none()));
        b.app.selection = ids[..2].to_vec();
        give(&mut b.app, &black);
        b.settle();
        let all = list(&b.app);
        assert_eq!(all.iter().find(|f| f.0 == black).unwrap().1, 2);
        assert_eq!(all.iter().map(|f| f.1).sum::<usize>(), 3);
        // Changed, both parts go along, in one step.
        let red = filament([200, 30, 30], "petg");
        change(&mut b.app, &black, red.clone());
        b.settle();
        assert!(ids[..2].iter().all(|id| of(b.app.doc.part(*id).unwrap()) == red));
        b.app.undo();
        assert!(ids[..2].iter().all(|id| of(b.app.doc.part(*id).unwrap()) == black));
        // A locked part stays as it is.
        b.app.doc.part_mut(ids[2]).unwrap().locked = true;
        let was = of(b.app.doc.part(ids[2]).unwrap());
        b.app.selection = vec![ids[2]];
        give(&mut b.app, &red);
        assert_eq!(of(b.app.doc.part(ids[2]).unwrap()), was);
    }

    #[test]
    fn a_new_one_waits_or_is_given_at_once() {
        let mut b = Bench::new("filament-new");
        b.boxes(2);
        crate::flow::go(&mut b.app, crate::flow::Step::Materials);
        let before = list(&b.app).len();
        make(&mut b.app);
        b.settle();
        assert_eq!(list(&b.app).len(), before + 1);
        assert_eq!(list(&b.app).last().unwrap().1, 0, "nothing is made of it yet");
        let waiting = chosen(&b.app).unwrap();
        b.app.selection = vec![b.app.doc.parts[0].id];
        give(&mut b.app, &waiting);
        b.settle();
        assert_eq!(of(&b.app.doc.parts[0]), waiting);
        assert!(list(&b.app).iter().all(|f| f.1 > 0));
        make(&mut b.app);
        assert_ne!(of(&b.app.doc.parts[0]), waiting, "what is selected gets it");
    }
}
