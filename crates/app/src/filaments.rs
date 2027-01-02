//! The Materials step: what the design is made of, as filaments. A filament
//! is a colour and a material, as on a spool. A click gives it to what is
//! selected; changing one changes everything made of it. With Surfaces the
//! filament is a brush, for single surfaces of a part.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use eframe::egui::{self, Color32, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};
use egui_phosphor::regular as icon;
use gp_kernel::materials;
use gp_kernel::glam::DVec3;
use gp_kernel::scene::{Id, Part};
use gp_kernel::surfaces::{self, Surface};

use crate::app::{App, Draft, Mode, ToastKind, Tool};
use crate::flow::Step;
use crate::i18n::{tr, trf};
use crate::model::Paint;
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
    /// Single surfaces are painted, not whole parts.
    surfaces: bool,
    /// The brush takes off what is painted.
    bare: bool,
    /// The faces of the part under the pointer, kept while it stays there.
    looked: Option<Looked>,
    /// The face under the pointer, lit as it would be, and what the views
    /// show of it now.
    over: Option<Paint>,
    lit: Option<Paint>,
}

impl State {
    /// What was chosen, for a lesson that goes back a step.
    pub fn kept(&self) -> State {
        State { chosen: self.chosen.clone(), fresh: self.fresh.clone(), surfaces: self.surfaces, bare: self.bare, ..State::default() }
    }
}

/// A part with the face that each of its triangles belongs to.
struct Looked {
    part: Id,
    key: u64,
    faces: Vec<Arc<Vec<usize>>>,
    of: Vec<usize>,
}

/// What is made of a filament.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Made {
    parts: usize,
    surfaces: usize,
}

impl Made {
    fn count(self) -> usize {
        self.parts + self.surfaces
    }

    fn words(self) -> String {
        let all = [(self.parts, "filament-parts"), (self.surfaces, "filament-surfaces")].into_iter().filter(|(n, _)| *n > 0).map(|(n, key)| trf(key, &[&n])).collect::<Vec<_>>();
        if all.is_empty() { tr("filament-unused") } else { all.join(" · ") }
    }
}

fn of(part: &Part) -> Filament {
    Filament { color: part.color, material: part.material.clone() }
}

fn on(part: &Part, s: &Surface) -> Filament {
    Filament { color: s.color, material: s.material.clone().or_else(|| part.material.clone()) }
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

/// Every filament of the design with what is made of it, and then those
/// that were made here and wait.
pub fn list(app: &App) -> Vec<(Filament, Made)> {
    let mut all: Vec<(Filament, Made)> = Vec::new();
    let mut add = |own: Filament, parts: usize, surfaces: usize| {
        let at = all.iter().position(|f| f.0 == own).unwrap_or_else(|| {
            all.push((own, Made::default()));
            all.len() - 1
        });
        all[at].1.parts += parts;
        all[at].1.surfaces += surfaces;
    };
    // Whole parts first: then no row moves away under somebody who paints.
    let printed = || app.doc.parts.iter().filter(|p| p.shape.is_printed());
    printed().for_each(|p| add(of(p), 1, 0));
    printed().for_each(|p| p.surfaces.iter().for_each(|s| add(on(p, s), 0, 1)));
    app.filaments.fresh.iter().for_each(|f| add(f.clone(), 0, 0));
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
    app.filaments.bare = false;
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
    for p in app.doc.parts.iter_mut().filter(|p| p.shape.is_printed()) {
        let there: Vec<bool> = p.surfaces.iter().map(|s| on(p, s) == *from).collect();
        for (s, _) in p.surfaces.iter_mut().zip(there).filter(|(_, t)| *t) {
            s.color = to.color;
            s.material.clone_from(&to.material);
        }
        if of(p) == *from {
            p.color = to.color;
            p.material.clone_from(&to.material);
        }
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
    app.filaments.fresh.retain(|f| used.iter().any(|u| u.0 == *f && u.1.count() == 0));
    app.filaments.fresh.push(new.clone());
    give(app, &new);
}

/// A row: the colour, the material, and how much is made of it.
fn row(app: &App, ui: &mut Ui, skin: &Skin, filament: &Filament, made: Made, on: bool) -> egui::Response {
    let high = skin.sized(32.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), high), Sense::click());
    let (name, made) = (filament.name(app), made.words());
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
    response.on_hover_text(format!("{hex}\n{}", tr(if app.filaments.surfaces { "filament-brush-hint" } else { "filament-row-hint" })))
}

fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

pub fn panel(app: &mut App, ui: &mut Ui) {
    let skin = app.skin.clone();
    let about = |ui: &mut Ui, key: &str| {
        ui.add(egui::Label::new(RichText::new(tr(key)).color(skin.muted)).wrap());
    };
    ui.horizontal_wrapped(|ui| {
        for (on, key) in [(false, "filaments-parts"), (true, "filaments-surfaces")] {
            if ui.selectable_label(app.filaments.surfaces == on, tr(key)).on_hover_text(tr(&format!("{key}-hint"))).clicked() {
                brush(app, on);
            }
        }
    });
    let by_surface = app.filaments.surfaces;
    about(ui, if by_surface { "filaments-paint" } else if app.selection.is_empty() { "filaments-select" } else { "filaments-give" });
    ui.add_space(4.0);
    ui.spacing_mut().item_spacing.y = 2.0;
    if by_surface && ui.add(egui::Button::selectable(app.filaments.bare, format!("{}   {}", icon::ERASER, tr("filament-bare"))).min_size(Vec2::new(ui.available_width(), skin.sized(32.0)))).on_hover_text(tr("filament-bare-hint")).clicked() {
        app.filaments.bare = true;
    }
    let now = chosen(app).filter(|_| !(by_surface && app.filaments.bare));
    let mut take = None;
    for (filament, made) in list(app) {
        if row(app, ui, &skin, &filament, made, now.as_ref() == Some(&filament)).clicked() {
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
    missing(app, ui);
    let Some(now) = chosen(app).filter(|_| !(by_surface && app.filaments.bare)) else { return };
    ui.add_space(8.0);
    ui.separator();
    ui.spacing_mut().item_spacing.y = 6.0;
    one(app, ui, &now);
}

/// The chosen filament: its colour, its material, and what that stands.
fn one(app: &mut App, ui: &mut Ui, now: &Filament) {
    let skin = app.skin.clone();
    let made = list(app).iter().find(|f| f.0 == *now).map_or(Made::default(), |f| f.1);
    let mut new = now.clone();
    egui::Grid::new("filament").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        crate::panels::row(ui, &tr("props-colour"), |ui| {
        let swatch = ui.color_edit_button_srgb(&mut new.color).on_hover_text(tr("filament-colour-hint"));
        swatch.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ColorWell, true, tr("props-colour")));
        ui.label(RichText::new(hex(new.color)).monospace().color(skin.muted));
        });
    crate::panels::row(ui, &tr("form-material"), |ui| {
        let list = egui::ComboBox::from_id_salt("filament-material").width(ui.available_width() - 8.0).truncate().selected_text(now.name(app)).show_ui(ui, |ui| {
            ui.selectable_value(&mut new.material, None, Filament { color: now.color, material: None }.name(app)).on_hover_text(tr("print-material-hint"));
            for m in materials::library() {
                let hint = crate::measure!("{:.0} MPa · {:.2} g/cm³\n{}", m.tensile_strength_mpa, m.density_g_cm3, m.good_for.join(", "));
                ui.selectable_value(&mut new.material, Some(m.id.clone()), &m.name).on_hover_text(hint);
            }
        });
        crate::start::seen(list.response, "filament-material");
        });
        if let Some(m) = now.material.as_deref().and_then(materials::find) {
            facts(ui, m);
        }
    });
    if made.count() > 1 {
        ui.add(egui::Label::new(RichText::new(trf("filament-changes", &[&made.words()])).color(skin.muted).small()).wrap());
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

/// The parts with painted surfaces that are not there any more after a
/// change, and how many those are.
fn lost(app: &App) -> (Vec<Id>, usize) {
    let gone: Vec<Id> = app.doc.parts.iter().filter(|p| !p.surfaces.is_empty()).filter(|p| app.scene.built(p.id).is_some_and(|b| b.is_whole() && b.painted().iter().any(Option::is_none))).map(|p| p.id).collect();
    let count: usize = gone.iter().filter_map(|id| app.scene.built(*id)).map(|b| b.painted().iter().filter(|f| f.is_none()).count()).sum();
    (gone, count)
}

fn forget(app: &mut App, gone: &[Id]) {
    for id in gone {
        let (Some(b), Some(part)) = (app.scene.built(*id), app.doc.part_mut(*id)) else { continue };
        surfaces::forget_gone(part, &b.mesh);
    }
}

fn missing(app: &mut App, ui: &mut Ui) {
    let (gone, count) = lost(app);
    if count == 0 {
        return;
    }
    let names = gone.iter().filter_map(|id| app.doc.part(*id)).map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ");
    ui.add_space(4.0);
    ui.add(egui::Label::new(RichText::new(format!("{}  {}", icon::WARNING, trf("surfaces-gone", &[&count]))).color(app.skin.warning)).wrap()).on_hover_text(names);
    if ui.button(tr("surfaces-forget")).clicked() {
        forget(app, &gone);
    }
}

// ---- painting surfaces -----------------------------------------------------

/// Turn from whole parts to single surfaces, or back.
pub fn brush(app: &mut App, on: bool) {
    app.filaments.surfaces = on;
    app.filaments.over = None;
    if on {
        // Handles and outlines would lie over the colours.
        let now = chosen(app).or_else(|| list(app).first().map(|f| f.0.clone()));
        app.filaments.chosen = now;
        app.selection.clear();
    }
}

/// Whether a click in a view paints a surface.
pub fn brushing(app: &App) -> bool {
    app.flow.step == Step::Materials && app.filaments.surfaces
}

/// Once a frame: a part that is selected is meant as a whole, and another
/// tool takes the place of the brush.
pub fn tick(app: &mut App) {
    let busy = !app.selection.is_empty() || app.tool != Tool::Select || app.mode != Mode::Object || app.draft != Draft::None;
    if app.filaments.surfaces && busy {
        brush(app, false);
    }
    if !brushing(app) {
        (app.filaments.over, app.filaments.looked) = (None, None);
    }
}

/// Esc puts the brush down.
pub fn escape(app: &mut App) -> bool {
    let was = brushing(app);
    if was {
        brush(app, false);
    }
    was
}

/// The face under the pointer in the colour it would get.
pub fn shown(app: &mut App) -> Option<Paint> {
    app.filaments.lit = app.filaments.over.take();
    app.filaments.lit.clone()
}

/// At the end of a frame: what the pointer lit, or left, is drawn.
pub fn settle(app: &App, ctx: &egui::Context) {
    if app.filaments.over != app.filaments.lit {
        ctx.request_repaint();
    }
}

/// The pointer in a view: the face under it is lit, a click paints it.
/// `hit` is the part, the place and the way it looks there.
pub fn pointer(app: &mut App, hit: Option<(Id, DVec3, DVec3)>, click: bool) {
    app.filaments.over = None;
    let Some((id, at, normal)) = hit else { return };
    let (Some(part), Some(built)) = (app.doc.part(id), app.scene.built(id)) else { return };
    if !part.shape.is_printed() || part.locked {
        if click {
            app.toast(tr(if part.locked { "why-locked" } else { "filament-not-printed" }), ToastKind::Info);
        }
        return;
    }
    let back = app.scene.pose(&app.doc, part).inverse();
    let (at, normal) = (back.transform_point3(at), back.transform_vector3(normal).normalize_or_zero());
    let brush = if app.filaments.bare { None } else { app.filaments.chosen.clone() };
    if brush.is_none() && !app.filaments.bare {
        return;
    }
    if click {
        let (at, normal) = (at.to_array(), normal.to_array());
        let mesh = built.mesh.clone();
        let Some(part) = app.doc.part_mut(id) else { return };
        match &brush {
            // In its own filament again it needs no paint.
            Some(f) if *f != of(part) => drop(surfaces::paint(part, &mesh, at, normal, f.color, f.material.as_deref())),
            _ => drop(surfaces::unpaint(part, &mesh, at, normal)),
        }
        return;
    }
    let key = built.key();
    if app.filaments.looked.as_ref().is_none_or(|l| (l.part, l.key) != (id, key)) {
        let all = gp_kernel::fea::Faces::new(&built.mesh).all();
        let mut of = vec![0; built.mesh.tris.len()];
        for (n, face) in all.iter().enumerate() {
            face.iter().for_each(|t| of[*t] = n);
        }
        app.filaments.looked = Some(Looked { part: id, key, faces: all.into_iter().map(Arc::new).collect(), of });
    }
    let Some(looked) = &app.filaments.looked else { return };
    let Some(face) = under(&built.mesh, at, normal).map(|t| looked.of[t]) else { return };
    let [r, g, b] = brush.as_ref().map_or(part.color, |f| f.color);
    let color = crate::skin::mix(Color32::from_rgb(r, g, b), app.skin.text, 0.25);
    let number = {
        let mut h = DefaultHasher::new();
        (id, key, face, color).hash(&mut h);
        h.finish()
    };
    let faces = looked.faces[face].iter().map(|t| (*t, color)).collect();
    app.filaments.over = Some(Paint { number, part: id, all: None, faces: Arc::new(faces) });
}

/// The triangle that a line along `normal` meets at a point of the mesh.
fn under(mesh: &gp_kernel::TriMesh, at: DVec3, normal: DVec3) -> Option<usize> {
    let off = |t: &[u32; 3]| {
        let p = t.map(|v| mesh.p(v));
        let n = (p[1] - p[0]).cross(p[2] - p[0]);
        let size = n.length();
        if size < 1e-12 || n.dot(normal) < 0.5 * size {
            return None;
        }
        // How far outside its three sides, and off its plane.
        let n = n / size;
        let out = (0..3).map(|k| (p[(k + 1) % 3] - p[k]).normalize_or_zero().cross(n).dot(at - p[k])).fold(0.0, f64::max);
        Some(out + (at - p[0]).dot(n).abs())
    };
    let best = mesh.tris.iter().enumerate().filter_map(|(i, t)| Some((i, off(t)?))).min_by(|a, b| a.1.total_cmp(&b.1))?;
    (best.1 < 0.05).then_some(best.0)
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
        assert_eq!(all.iter().find(|f| f.0 == black).unwrap().1.parts, 2);
        assert_eq!(all.iter().map(|f| f.1.count()).sum::<usize>(), 3);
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
        assert_eq!(list(&b.app).last().unwrap().1.count(), 0, "nothing is made of it yet");
        let waiting = chosen(&b.app).unwrap();
        b.app.selection = vec![b.app.doc.parts[0].id];
        give(&mut b.app, &waiting);
        b.settle();
        assert_eq!(of(&b.app.doc.parts[0]), waiting);
        assert!(list(&b.app).iter().all(|f| f.1.count() > 0));
        make(&mut b.app);
        assert_ne!(of(&b.app.doc.parts[0]), waiting, "what is selected gets it");
    }

    #[test]
    fn a_surface_is_painted_lit_and_taken_off_again() {
        let mut b = Bench::new("surfaces");
        b.app.run_command("add_box", serde_json::json!({"width": 20, "depth": 20, "height": 10, "position": [0, 0, 0]})).unwrap();
        b.settle();
        let id = b.app.doc.parts[0].id;
        crate::flow::go(&mut b.app, Step::Materials);
        b.settle();
        make(&mut b.app);
        let red = b.app.filaments.chosen.clone().unwrap();
        brush(&mut b.app, true);
        let (_, hi) = b.app.scene.bounds(&b.app.doc, None).unwrap();
        let top = Some((id, DVec3::new(hi.x - 7.0, hi.y - 8.0, hi.z), DVec3::Z));
        pointer(&mut b.app, top, false);
        assert_eq!(shown(&mut b.app).unwrap().faces.len(), 2, "the whole top is lit before the click");
        pointer(&mut b.app, top, true);
        b.settle();
        let made = |b: &Bench, f: &Filament| list(&b.app).iter().find(|l| l.0 == *f).map(|l| l.1);
        assert_eq!(made(&b, &red), Some(Made { parts: 0, surfaces: 1 }));
        assert_eq!(b.app.scene.built(id).unwrap().painted()[0].as_ref().unwrap().len(), 2);
        // Changed below the list, the surface goes along.
        let blue = Filament { color: [1, 2, 250], ..red.clone() };
        change(&mut b.app, &red, blue.clone());
        b.settle();
        assert_eq!(b.app.doc.parts[0].surfaces[0].color, blue.color);
        // The brush that takes off, and undo.
        b.app.filaments.bare = true;
        pointer(&mut b.app, top, true);
        b.settle();
        assert!(b.app.doc.parts[0].surfaces.is_empty());
        b.app.undo();
        assert_eq!(b.app.doc.parts[0].surfaces.len(), 1);
        // One that is not there any more is counted, and can be forgotten.
        assert_eq!(lost(&b.app), (vec![], 0));
        let mut off = b.app.doc.parts[0].surfaces[0].clone();
        (off.at, off.normal) = ([900.0; 3], [0.6, 0.0, 0.8]);
        (off.lo, off.hi) = (off.at, off.at);
        b.app.doc.parts[0].surfaces.push(off);
        b.settle();
        assert_eq!(lost(&b.app), (vec![id], 1));
        forget(&mut b.app, &[id]);
        b.settle();
        assert_eq!(b.app.doc.parts[0].surfaces.len(), 1);
        // A selected part is meant as a whole; Esc puts the brush down.
        b.app.selection = vec![id];
        b.settle();
        assert!(!brushing(&b.app));
        brush(&mut b.app, true);
        b.settle();
        assert!(brushing(&b.app));
        b.press(egui::Modifiers::NONE, egui::Key::Escape);
        assert!(!brushing(&b.app));
    }
}
