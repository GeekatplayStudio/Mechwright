//! What a combined part is made of, in Properties: every piece with its
//! sizes and its place, to be changed without taking the part apart.

use eframe::egui::{self, RichText, Ui};
use egui_phosphor::regular as icon;
use gp_kernel::glam::{DMat4, DVec3};
use gp_kernel::pieces::{self, Role};
use gp_kernel::scene::{Document, Id, to_transform};
use gp_kernel::shape::{Child, Shape, Transform};
use gp_kernel::sizes::Field;

use crate::app::{App, ToastKind};
use crate::i18n::{tr, trf};
use crate::model::Preview;
use crate::panels::{self, PLACE, TURN};
use crate::variables::Book;

#[derive(Default)]
pub struct State {
    chosen: Option<(Id, Vec<usize>)>,
    /// What is shown of it in the views, and what that was made from.
    shown: Option<(Child, DMat4, Option<Preview>)>,
    /// A copy that Alt has made for the drag that goes on.
    copied: Option<(Id, Vec<usize>)>,
}

/// The chosen piece as the handles of the views hold it.
#[derive(Clone)]
pub struct Held {
    pub id: Id,
    pub path: Vec<usize>,
    /// Its place when it was taken hold of.
    pub original: Transform,
    /// What that place is counted from, in the world.
    pub base: DMat4,
}

/// The chosen piece, when the handles are for it and not for the whole part:
/// it is seen in the views and may be moved.
pub fn held(app: &App) -> Option<Held> {
    let (id, path) = chosen(app)?;
    let part = app.doc.part(id).filter(|p| p.form.is_plain() && p.visible && !p.locked)?;
    let original = pieces::get(&part.shape, &path)?.transform;
    let base = app.doc.pose(part) * pieces::base_of(&part.shape, &path);
    Some(Held { id, path, original, base })
}

impl Held {
    /// Where the handles sit: in the middle of the piece.
    pub fn middle(&self, app: &App) -> DVec3 {
        let seen = app.pieces.shown.as_ref().and_then(|s| s.2.as_ref()).and_then(Preview::bounds);
        seen.map_or_else(|| self.base.transform_point3(self.original.pos.into()), |(lo, hi)| (lo + hi) / 2.0)
    }

    fn put(&self, app: &mut App, to: Transform) {
        if let Some(child) = app.doc.part_mut(self.id).and_then(|p| pieces::get_mut(&mut p.shape, &self.path)) {
            child.transform = to;
        }
    }

    /// Move it by so much in the world from where it was. The angles stay
    /// as they were typed.
    pub fn shift(&self, app: &mut App, delta: DVec3) {
        let mut to = self.original;
        if delta != DVec3::ZERO {
            let at = DVec3::from_array(to.pos) + self.base.inverse().transform_vector3(delta);
            // No dust from the turn of the part.
            to.pos = at.to_array().map(|v| (v * 1e6).round() / 1e6);
        }
        self.put(app, to);
    }

    pub fn child<'a>(&self, app: &'a App) -> Option<&'a Child> {
        pieces::get(&app.doc.part(self.id)?.shape, &self.path)
    }

    /// Give it another size, with its own zero point there in the world.
    pub fn resize(&self, app: &mut App, shape: Shape, at: DVec3) {
        let dust = |v: f64| (v * 1e6).round() / 1e6;
        let to = Transform { pos: self.base.inverse().transform_point3(at).to_array().map(dust), rot_deg: self.original.rot_deg };
        if let Some(child) = app.doc.part_mut(self.id).and_then(|p| pieces::get_mut(&mut p.shape, &self.path)) {
            child.shape = shape;
            child.transform = to;
        }
    }

    /// Turn it in the world from how it was.
    pub fn turn(&self, app: &mut App, world: &DMat4) {
        let same = world.abs_diff_eq(DMat4::IDENTITY, 1e-12);
        self.put(app, if same { self.original } else { to_transform(&(self.base.inverse() * *world * self.base * self.original.matrix())) });
    }
}

/// Alt on a handle: the piece stays, and a copy of it is moved. Says whether
/// there is one to move.
pub fn copy_for_drag(app: &mut App, held: &Held) -> bool {
    let Some(part) = app.doc.part_mut(held.id) else { return false };
    match pieces::copy(&mut part.shape, &held.path, [0.0; 3]) {
        Ok(path) => {
            app.pieces.chosen = Some((held.id, path.clone()));
            app.pieces.copied = Some((held.id, path));
            true
        }
        Err(_) => {
            app.toast(tr("piece-copy-body"), ToastKind::Info);
            false
        }
    }
}

/// The drag is over. A copy that never left its place is taken away again.
pub fn settle_copy(app: &mut App, moved: bool) {
    let Some((id, path)) = app.pieces.copied.take() else { return };
    if moved {
        app.toast(trf("toast-copied", &[&1]), ToastKind::Info);
    } else if let Some(part) = app.doc.part_mut(id) {
        pieces::uncopy(&mut part.shape, &path);
        let mut from = path;
        from.last_mut().map(|n| *n -= 1);
        app.pieces.chosen = Some((id, from));
    }
}

/// Another project is there, with parts of the same numbers.
pub fn drop_drag(app: &mut App) {
    app.pieces.copied = None;
}

impl State {
    #[cfg(test)]
    pub fn choose(&mut self, id: Id, path: Vec<usize>) {
        self.chosen = Some((id, path));
    }
}

/// The piece that is chosen in the one selected part.
pub fn chosen(app: &App) -> Option<(Id, Vec<usize>)> {
    let (id, path) = app.pieces.chosen.as_ref()?;
    let there = app.selection[..] == [*id] && app.doc.part(*id).is_some_and(|p| pieces::get(&p.shape, path).is_some());
    there.then(|| (*id, path.clone()))
}

/// Choose a piece, or none.
pub fn choose(app: &mut App, piece: Option<(Id, Vec<usize>)>) {
    app.pieces.chosen = piece;
}

/// Once a frame, before the views are drawn: the piece that is chosen is
/// shown in them, also where it only takes something away.
pub fn tick(app: &mut App) -> Option<Preview> {
    let Some((id, path)) = chosen(app) else {
        app.pieces = State::default();
        return None;
    };
    let part = app.doc.part(id).filter(|p| p.form.is_plain() && p.visible)?;
    let piece = pieces::list(&part.shape).into_iter().find(|p| p.path == path)?;
    let at = app.doc.pose(part) * piece.place;
    if let Some((child, was, shown)) = &app.pieces.shown && child == piece.child && *was == at {
        return shown.clone();
    }
    let child = piece.child.clone();
    let mut doc = Document::default();
    let new = doc.add(child.shape.clone(), child.fill, to_transform(&at));
    if let Some(p) = doc.part_mut(new) {
        let [r, g, b, _] = app.skin.accent.to_array();
        p.color = [r, g, b];
    }
    let shown = Preview::between(&Document::default(), &doc, &app.fonts).ok();
    app.pieces.shown = Some((child, at, shown.clone()));
    shown
}

fn sign(role: Role) -> (&'static str, &'static str) {
    match role {
        Role::Body => (icon::CUBE, "piece-body"),
        Role::Joined => (icon::UNITE, "piece-joined"),
        Role::Cut => (icon::SUBTRACT, "piece-cut"),
        Role::Shared => (icon::INTERSECT, "piece-shared"),
    }
}

/// The sizes of a piece in a few signs: "⌀ 10 × 20".
fn in_short(shape: &Shape) -> String {
    let all: Vec<String> = panels::numbers(shape).into_iter().filter(|n| matches!(n.0, "label-width" | "label-depth" | "label-height" | "label-length" | "label-diameter")).map(|(key, v)| {
        let v = crate::changes::number(v);
        if key == "label-diameter" { format!("⌀{v}") } else { v }
    }).collect();
    // A height alone would not say what it is.
    if all.len() == 1 && shape.kind() != "sphere" { format!("{} {}", tr("size-h"), all[0]) } else { all.join(" × ") }
}

pub fn section(app: &mut App, ui: &mut Ui, id: Id) {
    let Some(part) = app.doc.part(id) else { return };
    let list: Vec<(Vec<usize>, Role, String, String, bool)> = pieces::list(&part.shape).into_iter().enumerate().map(|(i, p)| {
        let name = if p.child.name.is_empty() { trf("piece-number", &[&(i + 1)]) } else { p.child.name.clone() };
        (p.path, p.role, name, in_short(&p.child.shape), p.child.off)
    }).collect();
    if list.is_empty() {
        return;
    }
    let skin = app.skin.clone();
    let now = chosen(app).map(|c| c.1);
    let mut click = None;
    ui.horizontal(|ui| {
        ui.label(RichText::new(trf("piece-list", &[&list.len()])).weak());
        crate::ui::help_button(ui, "changing-a-piece-of-a-combined-part", &tr("piece-list-name"));
    });
    egui::ScrollArea::vertical().id_salt(("pieces", id)).max_height(190.0).auto_shrink([false, true]).show(ui, |ui| {
        for (path, role, name, sizes, off) in &list {
            ui.horizontal(|ui| {
                ui.add_space(12.0 * (path.len() - 1) as f32);
                let (icon, what) = sign(*role);
                let mut text = RichText::new(format!("{icon}  {name}"));
                if *off {
                    text = text.strikethrough().color(skin.muted);
                }
                let on = now.as_ref() == Some(path);
                let button = ui.add(egui::Button::selectable(on, text).right_text(RichText::new(sizes).color(skin.muted).small()).truncate().min_size(egui::vec2(ui.available_width(), 0.0)));
                let words = [tr(what), if *off { tr("piece-is-out") } else { String::new() }].join(" ");
                let about = format!("{name}: {} {sizes}", words.trim());
                // What is cut out is pointed at by the lessons.
                let button = if *role == Role::Body { button } else { crate::start::seen(button, "piece") };
                if crate::access::tip(button, about.trim().to_owned()).clicked() {
                    click = Some((!on).then(|| (id, path.clone())));
                }
            });
        }
    });
    if let Some(c) = click {
        app.pieces.chosen = c;
    }
    let Some((_, path)) = chosen(app) else { return };
    ui.indent("piece", |ui| one(app, ui, id, &path, list.iter().find(|l| l.0 == path).is_some_and(|l| l.1 == Role::Body)));
}

/// The fields of the piece that is chosen.
fn one(app: &mut App, ui: &mut Ui, id: Id, path: &[usize], body: bool) {
    let mut book = Book::of(&app.doc, &[id], path);
    let Some(part) = app.doc.parts.iter_mut().find(|p| p.id == id) else { return };
    let Some(at) = pieces::place(&part.shape, path) else { return };
    let Some(piece) = pieces::get_mut(&mut part.shape, path) else { return };
    panels::sizes_of(ui, &mut book, &mut piece.shape);
    ui.label(RichText::new(tr("piece-place")).weak().small()).on_hover_text(tr("piece-place-hint"));
    let moved = panels::xyz_linked(ui, &mut book, Field::Place, &[at], PLACE, "mm");
    ui.label(RichText::new(tr("props-rotation")).weak().small());
    if let Some((axis, v)) = panels::xyz_linked(ui, &mut book, Field::Turn, &[piece.transform.rot_deg], TURN, "") {
        piece.transform.rot_deg[axis] = v;
    }
    let off = piece.off;
    if let Some((axis, v)) = moved {
        let mut to = at;
        to[axis] = v;
        pieces::move_to(&mut part.shape, path, to);
    }
    book.write(app, &[id], path);
    let mut failed = false;
    ui.horizontal_wrapped(|ui| {
        if crate::outline::candidate(app).is_some() && ui.button(format!("{}  {}", icon::BEZIER_CURVE, tr("modify-outline"))).clicked() {
            crate::outline::open(app);
        }
        let mut out = off;
        let tick = ui.add_enabled_ui(!body, |ui| crate::ui::checkbox(ui, &mut out, tr("piece-leave-out"))).inner;
        if tick.on_hover_text(tr("piece-leave-out-hint")).on_disabled_hover_text(tr("piece-body-stays")).changed()
            && let Some(part) = app.doc.part_mut(id)
        {
            failed = pieces::leave_out(&mut part.shape, path, out).is_err();
        }
        let button = ui.add_enabled(!body, egui::Button::new(format!("{}  {}", icon::COPY_SIMPLE, tr("piece-copy"))));
        if button.on_hover_text(tr("piece-copy-hint")).on_disabled_hover_text(tr("piece-copy-body")).clicked() {
            // As far off as the copy of a whole part.
            let step = app.settings.grid_step.max(1.0) * 10.0;
            if let Some(Ok(new)) = app.doc.part_mut(id).map(|p| pieces::copy(&mut p.shape, path, [step, step, 0.0])) {
                app.pieces.chosen = Some((id, new));
            }
        }
        let button = ui.add_enabled(!body, egui::Button::new(format!("{}  {}", icon::ARROW_SQUARE_OUT, tr("piece-take-out"))));
        if button.on_hover_text(tr("piece-take-out-hint")).on_disabled_hover_text(tr("piece-body-stays")).clicked() {
            match app.doc.take_out(id, path) {
                Ok(new) => {
                    app.pieces.chosen = None;
                    app.selection = vec![new];
                }
                Err(_) => failed = true,
            }
        }
    });
    if failed {
        app.toast(tr("piece-last"), ToastKind::Info);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_chosen_piece_is_shown_and_its_outline_can_be_edited() {
        let (mut app, ctx) = crate::command::tests::app("pieces");
        for (w, name) in [(40, "plate"), (10, "window")] {
            app.run_command("add_extrusion", json!({"rect": [w, w], "height": 5, "name": name, "position": [7, 0, 0]})).unwrap();
        }
        let id = app.run_command("combine", json!({"ids": [1, 2], "operation": "cut"})).unwrap()["id"].as_u64().unwrap();
        app.build_parts();
        app.end_frame(&ctx);
        app.selection = vec![id];
        assert!(tick(&mut app).is_none());
        app.pieces.chosen = Some((id, vec![1]));
        let (lo, hi) = tick(&mut app).unwrap().bounds().unwrap();
        assert!((lo.x - 2.0).abs() < 1e-6 && (hi.x - 12.0).abs() < 1e-6, "{lo} {hi}");

        assert_eq!(crate::outline::candidate(&app), Some(id));
        crate::outline::open(&mut app);
        let Some(Shape::Extrude { profile, .. }) = pieces::get(&app.doc.part(id).unwrap().shape, &[1]).map(|c| c.shape.clone()) else { panic!() };
        assert!(matches!(profile, gp_kernel::profile::Profile::Rect { .. }));
        let s = gp_kernel::sketch::of(&pieces::get(&app.doc.part(id).unwrap().shape, &[1]).unwrap().shape).unwrap().0;
        assert!(crate::outline::change(&mut app, s.with(gp_kernel::sketch::Rule::Length { line: 0, mm: 20.0 })));
        let (lo, hi) = tick(&mut app).unwrap().bounds().unwrap();
        assert!((hi.x - lo.x - 20.0).abs() < 1e-6);

        // Another part, or the piece taken out: nothing is chosen any more.
        app.doc.take_out(id, &[1]).unwrap();
        assert!(chosen(&app).is_none() && tick(&mut app).is_none());
        assert!(app.pieces.chosen.is_none());
    }
}
