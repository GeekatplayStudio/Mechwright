//! What goes along with other parts: belts with their wheels, and seats
//! with the bought parts that stand in them. Done once an edit is finished,
//! as part of the same step to undo.

use eframe::egui::{self, RichText, Ui};
use gp_kernel::drives::{Kind, Strand};
use gp_kernel::follow::{self, Did, Why};
use gp_kernel::scene::Id;

use crate::app::{App, ToastKind};
use crate::i18n::{tr, trf};

/// Why something stayed, in the user's language.
fn why(w: &Why) -> String {
    match w {
        Why::Tilted => tr("follow-tilted"),
        Why::Beside(mm) => trf("follow-beside", &[&crate::changes::number((mm * 10.0).round() / 10.0)]),
        Why::Close => tr("follow-close"),
        Why::Inside => tr("follow-inside"),
        Why::Formed => tr("follow-formed"),
        Why::Away => tr("follow-away"),
        Why::Changed => tr("follow-changed"),
        Why::Gone => tr("follow-gone"),
        Why::Outline(text) => trf("follow-outline-not", &[&crate::outline::said(text)]),
        Why::Failed(text) => trf("form-refused", &[text]),
    }
}

/// An edit has settled: what goes along does so now, and says so.
pub fn go_along(app: &mut App) {
    let before = app.committed().clone();
    let mut after = app.doc.clone();
    let all = match gp_kernel::guarded(|| Ok(follow::follow(&before, &mut after, &app.fonts))) {
        Ok(all) => all,
        Err(_) => return,
    };
    app.doc = after;
    for f in &all {
        let name = |id: Id| app.doc.part(id).map_or_else(String::new, |p| p.name.clone());
        match &f.did {
            Did::Belt { strand, .. } => app.toast(crate::forms_answers::belt_to_buy(strand), ToastKind::Info),
            Did::Linked { copies } => app.toast(trf("follow-linked", &[&name(f.part), copies]), ToastKind::Info),
            Did::Seat { of } => app.toast(trf("follow-seat", &[&name(*of), &name(f.part)]), ToastKind::Info),
            Did::Outline { of } => app.toast(trf("follow-outline", &[&name(f.part), &name(*of)]), ToastKind::Info),
            // A belt that cannot run is told by its name, a seat by that of
            // the part that should stand in it.
            Did::Not { of, why: w } => {
                let who = if matches!(w, Why::Away | Why::Changed) { *of } else { f.part };
                app.toast(format!("{}: {}", name(who), why(w)), ToastKind::Info);
            }
        }
    }
}

/// Do something with a belt; what fails changes nothing.
fn attempt<T>(app: &mut App, f: impl FnOnce(&mut gp_kernel::scene::Document) -> Result<T, Why>) {
    let before = app.doc.clone();
    if let Err(w) = f(&mut app.doc) {
        app.doc = before;
        app.toast(why(&w), ToastKind::Info);
    }
}

fn caution(app: &App, ui: &mut Ui, text: String) {
    ui.add(egui::Label::new(RichText::new(format!("{}  {text}", egui_phosphor::regular::WARNING)).color(app.skin.warning)).wrap());
}

/// The wheels of a belt and how it fits, for the belt and for its wheels.
pub fn belt_section(app: &mut App, ui: &mut Ui, id: Id) {
    let Some((belt, own)) = follow::belt_of(&app.doc, id) else { return };
    let Some(part) = app.doc.part(belt) else { return };
    let (Some(on), gp_kernel::shape::Shape::Device(key)) = (part.belt.clone(), &part.shape) else { return };
    let Some((strand, kind)) = Strand::from_id(key).and_then(|s| s.kind().ok().map(|k| (s, k))) else { return };
    let laid = follow::lay(&app.doc, part);
    ui.add_space(4.0);
    if own.is_some() {
        ui.label(RichText::new(crate::forms_answers::belt_to_buy(&strand)).strong());
    }
    let round = matches!(kind, Kind::Round(_));
    let mut asked = None;
    egui::Grid::new("belt_wheels").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        for (i, w) in on.wheels.iter().enumerate() {
            let name = app.doc.part(w.part).map_or_else(String::new, |p| p.name.clone());
            let label = RichText::new(name);
            ui.label(if own == Some(i) { label.strong() } else { label });
            if w.idler {
                ui.label(RichText::new(tr("belt-idler-hint")).weak());
            } else {
                let [least, most] = follow::sizes(kind, w.bore, on.play);
                let mut size = w.size;
                let field = if round { crate::number::mm(&mut size).speed(0.5).max_decimals(1).suffix(crate::i18n::units(" mm")) } else { crate::number::plain(&mut size).speed(0.1).max_decimals(0).suffix(format!(" {}", tr("belt-teeth"))) };
                // Typed through to the end before the wheel is made.
                if ui.add(field.range(least..=most).update_while_editing(false)).on_hover_text(tr("belt-size-hint")).changed() {
                    asked = Some((i, if round { size } else { size.round() }));
                }
            }
            ui.end_row();
        }
    });
    if let Some((i, size)) = asked {
        attempt(app, |doc| follow::resize_wheel(doc, belt, i, size));
        return;
    }
    match &laid {
        Some(Ok(l)) => {
            let off = (l.way - l.strand.length).abs();
            if let (Some(right), true) = (l.right, off > 0.02) {
                let text = trf("belt-distance", &[&crate::changes::number(l.distance), &crate::changes::number(right)]);
                if off > follow::slack(&kind) { caution(app, ui, text) } else { drop(ui.add(egui::Label::new(RichText::new(text).weak()).wrap())) }
                if crate::ui::step_button(ui, &app.skin.clone(), &tr("belt-fit"), false).on_hover_text(tr("belt-fit-hint")).clicked() {
                    attempt(app, |doc| follow::fit_distance(doc, belt, own.unwrap_or(1)));
                }
            } else if off > follow::slack(&kind) {
                caution(app, ui, trf("belt-slack", &[&crate::forms_answers::short(off)]));
            }
        }
        Some(Err(w)) => caution(app, ui, why(w)),
        None => {}
    }
    let mut goes = !on.loose;
    if crate::ui::checkbox(ui, &mut goes, tr("belt-follows")).on_hover_text(tr("belt-follows-hint")).changed() {
        follow::set_loose(&mut app.doc, belt, !goes);
        if goes {
            follow::refit(&mut app.doc, belt);
        }
    }
}

/// Whether the seat of a bought part goes along with it.
pub fn seat_choice(app: &mut App, ui: &mut Ui, id: Id) {
    let all: Vec<bool> = app.doc.parts.iter().flat_map(follow::seats).filter(|s| s.0 == id).map(|s| s.1).collect();
    if all.is_empty() {
        return;
    }
    let mut goes = !all.iter().all(|l| *l);
    if crate::ui::checkbox(ui, &mut goes, tr("seat-follows")).on_hover_text(tr("seat-follows-hint")).changed() {
        follow::set_loose(&mut app.doc, id, !goes);
    }
}
