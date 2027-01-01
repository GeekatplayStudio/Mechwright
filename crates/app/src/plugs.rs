//! Room for plugs, with the Properties of a placed board: what keeps a plug
//! out, the button that cuts openings, and the switch that shows the room.

use eframe::egui::{self, RichText, Ui};
use egui_phosphor::regular as icon;
use gp_kernel::devices::{self, Device};
use gp_kernel::drives::Strand;
use gp_kernel::glam::DMat4;
use gp_kernel::mesh::Solid;
use gp_kernel::plugs::{self, Found, Need, Other, Trouble, Turn};
use gp_kernel::scene::Id;
use gp_kernel::shape::Shape;

use crate::app::{App, ToastKind};
use crate::forms_answers::short;
use crate::i18n::{tr, trf};

const WORDS: [&str; 5] = ["plug-straight", "plug-up", "plug-down", "plug-left", "plug-right"];

/// So many lines are said at most: a board can have thirty connectors.
const LINES: usize = 6;

#[derive(Default)]
pub struct State {
    /// What was found last, and for which board in which document.
    last: Option<((Id, u64, Turn), Result<Vec<Found>, String>)>,
    /// The plugs that are asked about, and for which board. What is shown
    /// says it by itself.
    turn: Option<(Id, Turn)>,
}

fn turn_of(app: &App, id: Id) -> Turn {
    app.doc.plug_turn(id).or(app.plugs.turn.filter(|t| t.0 == id).map(|t| t.1)).unwrap_or_default()
}

/// The board that this part is, when plugs go into it.
fn board(app: &App, id: Id) -> Option<&'static Device> {
    let Shape::Device(key) = &app.doc.part(id)?.shape else { return None };
    devices::find(key).filter(|d| !plugs::rooms(d, Turn::Straight).is_empty())
}

fn pose(app: &App, id: Id) -> Option<DMat4> {
    Some(app.doc.pose(app.doc.part(id)?))
}

fn look(app: &App, id: Id, dev: &Device, turn: Turn) -> Result<Vec<Found>, String> {
    let solids: Vec<(Id, Solid, bool)> = app
        .doc
        .parts
        .iter()
        .filter(|p| p.id != id && p.visible && plugs::shown(&p.shape).is_none())
        .filter(|p| !matches!(&p.shape, Shape::Device(k) if Strand::from_id(k).is_some()) && gp_kernel::cables::Cable::of(&p.shape).is_none())
        .filter_map(|p| Some((p.id, app.scene.built(p.id)?.solid.as_ref().ok()?.transformed(&app.doc.pose(p)), plugs::is_metal(&p.shape))))
        .collect();
    let others: Vec<Other> = solids.iter().map(|(id, solid, metal)| Other { id: *id, solid, metal: *metal }).collect();
    plugs::look(dev, turn, &pose(app, id).unwrap_or_default(), &others).map_err(|e| e.to_string())
}

fn line(app: &App, rooms: &[plugs::Room], f: &Found) -> String {
    let room = &rooms[f.room];
    let part = app.doc.part(f.part).map_or("", |p| p.name.as_str());
    let c = &room.component;
    match f.trouble {
        Trouble::Closed => trf("plug-closed", &[c, &part]),
        Trouble::HeldOff { mm } if room.need == Need::Card => trf("plug-card", &[c, &part, &short(mm)]),
        Trouble::HeldOff { mm } => trf("plug-held-off", &[c, &part, &short(mm)]),
        Trouble::InTheWay { mm } => trf("plug-in-the-way", &[c, &part, &short(mm)]),
        Trouble::Low { mm } => trf("plug-low", &[c, &part, &short(mm)]),
        Trouble::Metal => trf("plug-metal", &[c, &part]),
    }
}

/// The list of ways in which a cable can leave its plug. Gives the one that
/// was chosen when it is another.
pub fn turn_list(ui: &mut Ui, salt: impl std::hash::Hash + std::fmt::Debug, turn: Turn, about: Option<&str>) -> Option<Turn> {
    let words = WORDS.map(tr);
    let mut pick = turn;
    ui.horizontal(|ui| {
        let label = ui.label(tr("plug-turned"));
        let now = &words[Turn::ALL.iter().position(|t| *t == turn).unwrap_or(0)];
        let combo = egui::ComboBox::from_id_salt(salt).width(ui.available_width().min(200.0)).selected_text(now).show_ui(ui, |ui| {
            for (t, word) in Turn::ALL.into_iter().zip(&words) {
                ui.selectable_value(&mut pick, t, word);
            }
        });
        let list = match about {
            Some(about) => combo.response.accessible_name(crate::access::of(about, &tr("plug-turned"))),
            None => combo.response.labelled_by(label.id),
        };
        list.on_hover_text(tr("plug-turned-hint"));
    });
    (pick != turn).then_some(pick)
}

/// With the sizes of a board: whether its plugs go in.
pub fn section(app: &mut App, ui: &mut Ui, id: Id) {
    let Some(dev) = board(app, id) else { return };
    let (now, turn) = (app.scene.doc_key(), turn_of(app, id));
    // While things move the last answer stays.
    if app.plugs.last.as_ref().is_none_or(|((of, key, way), _)| (*of, *way) != (id, turn) || (*key != now && !app.playing)) {
        app.plugs.last = Some(((id, now, turn), look(app, id, dev, turn)));
    }
    let Some((_, found)) = app.plugs.last.clone() else { return };
    let rooms = plugs::rooms(dev, turn);
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("plug-room")).strong());
        crate::ui::help_button(ui, "room-for-plugs", &tr("plug-room"));
    });
    if rooms.iter().any(|r| r.need == Need::Plug) {
        if let Some(pick) = turn_list(ui, "plug-turned", turn, None) {
            app.plugs.turn = Some((id, pick));
            if app.doc.plug_room(id).is_some() && let Err(why) = app.doc.show_plug_room(id, pick, &tr("plug-room")) {
                app.toast(why.to_string(), ToastKind::Bad);
            }
        }
    }
    let found = match found {
        Ok(found) => found,
        Err(why) => {
            ui.label(RichText::new(why).weak());
            return;
        }
    };
    let said = |ui: &mut Ui, glyph: &str, ink: egui::Color32, text: String| {
        ui.horizontal_top(|ui| {
            ui.label(RichText::new(glyph).color(ink));
            ui.add(egui::Label::new(RichText::new(text).small()).wrap());
        });
    };
    if found.is_empty() {
        said(ui, icon::CHECK_CIRCLE, app.skin.success, tr("plug-free"));
    }
    for f in found.iter().take(LINES) {
        // Leads and antennas may be no matter: nobody has to use them.
        let (glyph, ink) = if matches!(f.trouble, Trouble::Low { .. } | Trouble::Metal) { (icon::INFO, app.skin.muted) } else { (icon::WARNING, app.skin.danger) };
        said(ui, glyph, ink, line(app, &rooms, f));
    }
    if found.len() > LINES {
        ui.label(RichText::new(trf("plug-more", &[&(found.len() - LINES)])).small().weak());
    }
    let printed = |id: Id| app.doc.part(id).is_some_and(|p| !p.locked && p.shape.is_printed());
    let can = found.iter().any(|f| matches!(rooms[f.room].need, Need::Plug | Need::Card) && printed(f.part));
    let button = egui::Button::new(format!("{}  {}", icon::PLUG, tr("plug-cut")));
    if ui.add_enabled(can, button).on_hover_text(tr("plug-cut-hint")).on_disabled_hover_text(tr("plug-cut-none")).clicked() {
        cut(app, id, dev, turn, &found);
    }
    let shown = app.doc.plug_room(id);
    let mut on = shown.is_some();
    if crate::ui::checkbox(ui, &mut on, tr("plug-show")).on_hover_text(tr("plug-show-hint")).changed() {
        if let Some(room) = shown {
            app.doc.remove(&[room]);
        } else if let Err(why) = app.doc.show_plug_room(id, turn, &tr("plug-room")) {
            app.toast(why.to_string(), ToastKind::Bad);
        }
    }
}

fn cut(app: &mut App, id: Id, dev: &Device, turn: Turn, found: &[Found]) {
    let Some(pose) = pose(app, id) else { return };
    let margin = devices::EnclosureOptions::default().cutout_margin;
    let done = plugs::cutters(dev, turn, &pose, found, margin).and_then(|mut tools| {
        tools.retain(|(id, _)| app.doc.part(*id).is_some_and(|p| !p.locked && p.shape.is_printed()));
        app.doc.cut_plug_room(tools, &tr("plug-room"))
    });
    match done {
        Ok(cut) => app.toast(trf("toast-plugs-cut", &[&cut.len()]), ToastKind::Good),
        Err(why) => app.toast(why.to_string(), ToastKind::Bad),
    }
}
