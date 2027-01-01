//! Cables in the window: where one begins and ends, as a field of its form,
//! and what is known about one that was laid, in Properties.

use eframe::egui::{self, RichText, Ui};
use egui_phosphor::regular as icon;
use gp_kernel::cables::{self, Cable, End};
use gp_kernel::devices;
use gp_kernel::glam::DVec3;
use gp_kernel::plugs::{self, Need, Turn};
use gp_kernel::scene::{Document, Id};
use gp_kernel::shape::Shape;
use serde_json::{Value, json};

use crate::app::App;
use crate::forms_table::Values;
use crate::i18n::{tr, trf};

pub const KEY: &str = "add-cable";

/// Every connector a cable can begin at: the board and its name.
fn all(doc: &Document) -> Vec<(Id, String)> {
    doc.parts.iter().filter(|p| p.visible).flat_map(|p| cables::connectors(&p.shape).into_iter().map(|c| (p.id, c))).collect()
}

fn at_board(board: Id, connector: &str) -> Value {
    json!({"board": board, "connector": connector})
}

fn at_place(at: DVec3, way: DVec3) -> Value {
    json!({"point": at.to_array().map(|v| (v * 100.0).round() / 100.0 + 0.0), "way": way.to_array().map(|v| (v * 1000.0).round() / 1000.0 + 0.0)})
}

/// Boards that are there are likely what is to be wired: those that are
/// selected, or else the first two.
pub fn from_selection(app: &App, key: &str, v: &mut Values) {
    if key != KEY {
        return;
    }
    let printed = app.selection.iter().filter_map(|id| app.doc.part(*id)).filter(|p| p.shape.is_printed() && !p.locked).map(|p| p.id);
    v.insert("through".into(), json!(printed.collect::<Vec<_>>()));
    if v.contains_key("cable") {
        return;
    }
    let ends = all(&app.doc);
    let mut boards: Vec<Id> = ends.iter().map(|e| e.0).collect();
    boards.dedup();
    // Selected ones first, in the order they were clicked.
    boards.sort_by_key(|id| app.selection.iter().position(|s| s == id).unwrap_or(usize::MAX));
    let first = |board: Id| ends.iter().find(|e| e.0 == board).map(|e| at_board(board, &e.1));
    let Some(from) = boards.first().and_then(|b| first(*b)) else { return };
    let to = boards.get(1).and_then(|b| first(*b)).or_else(|| {
        // Nothing else to plug into: some way off, to be dragged along.
        let end: End = serde_json::from_value(from.clone()).ok()?;
        let start = cables::start(&app.doc, &end).ok()?;
        let way = start.way?;
        Some(at_place(start.at + way * 60.0, -way))
    });
    v.insert("from".into(), from);
    to.map(|to| v.insert("to".into(), to));
}

/// A click in a view says where: the connector of a board that is nearest,
/// or that spot, away from the surface.
pub fn picked(doc: &Document, at: DVec3, part: Option<Id>, normal: Option<DVec3>) -> Value {
    let on = part.and_then(|id| doc.part(id));
    let near = on.and_then(|p| {
        cables::connectors(&p.shape).into_iter().filter_map(|c| {
            let end = End { board: Some(p.id), connector: Some(c.clone()), ..End::default() };
            let s = cables::start(doc, &end).ok()?;
            Some((c, (s.at - s.way.unwrap_or(DVec3::ZERO) * s.plug).distance(at)))
        }).min_by(|a, b| a.1.total_cmp(&b.1)).map(|c| at_board(p.id, &c.0))
    });
    near.unwrap_or_else(|| at_place(at, normal.unwrap_or(DVec3::Z)))
}

/// Whether a plug goes into it, that may be right-angled.
fn is_plug(doc: &Document, end: &End) -> bool {
    let Some(Shape::Device(key)) = end.board.and_then(|b| doc.part(b)).map(|p| &p.shape) else { return false };
    devices::find(key).is_some_and(|d| plugs::rooms(d, Turn::Straight).iter().any(|r| r.need == Need::Plug && Some(&r.component) == end.connector.as_ref()))
}

/// One end of a cable. `about` is its name, `pick` the button that takes it
/// from a click.
pub fn end(doc: &Document, ui: &mut Ui, name: &'static str, about: &str, value: &mut Value, pick: impl FnOnce(&mut Ui)) {
    let now: End = serde_json::from_value(value.clone()).unwrap_or_default();
    let title = |board: Id, c: &str| format!("{} · {c}", doc.part(board).map_or("", |p| p.name.as_str()));
    let shown = match (now.board, &now.connector) {
        (Some(b), Some(c)) if doc.part(b).is_some() => title(b, c),
        (Some(_), _) => tr("form-choose"),
        _ => tr("cable-place"),
    };
    let wide = (ui.available_width() - 44.0).max(70.0);
    ui.allocate_ui(egui::vec2(wide, ui.spacing().interact_size.y), |ui| {
        egui::ComboBox::from_id_salt((KEY, name)).width(wide).truncate().selected_text(shown).show_ui(ui, |ui| {
            if ui.selectable_label(now.board.is_none(), tr("cable-place")).clicked() && now.board.is_some() {
                // It starts where the plug was.
                let start = cables::start(doc, &now).ok();
                *value = start.map_or_else(|| at_place(DVec3::ZERO, DVec3::Z), |s| at_place(s.at, s.way.unwrap_or(DVec3::Z)));
            }
            for (board, c) in all(doc) {
                let on = now.board == Some(board) && now.connector.as_ref() == Some(&c);
                if ui.push_id((board, &c), |ui| ui.selectable_label(on, title(board, &c))).inner.clicked() {
                    *value = at_board(board, &c);
                }
            }
        }).response.accessible_name(about);
    });
    pick(ui);
    ui.end_row();
    if now.board.is_some() {
        if is_plug(doc, &now) {
            let turn = now.turned.as_deref().and_then(Turn::from_id).unwrap_or_default();
            if let Some(turn) = crate::plugs::turn_list(ui, (KEY, name, "turned"), turn, Some(about)) {
                match turn {
                    Turn::Straight => drop(value.as_object_mut().map(|o| o.remove("turned"))),
                    _ => value["turned"] = json!(turn.id()),
                }
            }
        }
        return;
    }
    let mut at = now.point.unwrap_or_default();
    let before = at;
    for (n, axis) in at.iter_mut().zip(["X ", "Y ", "Z "]) {
        ui.add(crate::number::mm(n).speed(0.2).max_decimals(2).prefix(axis)).accessible_name(crate::access::of(about, axis.trim()));
    }
    if at != before {
        value["point"] = json!(at);
    }
    ui.end_row();
    ui.label(tr("cable-way"));
    let (list, way) = crate::forms::way_list(ui, (KEY, name, "way"), now.way.unwrap_or_default());
    list.accessible_name(crate::access::of(about, &tr("cable-way")));
    if let Some(way) = way {
        value["way"] = json!(way);
    }
}

/// How long a cable to buy, in the user's language.
pub fn to_buy(c: &Cable) -> String {
    trf("cable-buy", &[&format!("{:.0}", c.to_buy()), &crate::forms_answers::short(c.diameter)])
}

/// With the sizes of a cable: how long it is, and how to lay it again.
pub fn section(app: &mut App, ui: &mut Ui, id: Id) {
    let Some(part) = app.doc.part(id) else { return };
    let Some(cable) = Cable::of(&part.shape) else { return };
    // What it is plugged into may have moved, or the cable itself.
    let pose = app.doc.pose(part);
    let ends = [(&cable.from, cable.points.first()), (&cable.to, cable.points.last())];
    let moved = ends.into_iter().any(|(end, at)| {
        let at = at.map(|p| pose.transform_point3(DVec3::from_array(*p)));
        !cables::start(&app.doc, end).ok().zip(at).is_some_and(|(s, at)| s.at.distance(at) < 0.05)
    });
    let skin = app.skin.clone();
    ui.add_space(6.0);
    let said = |ui: &mut Ui, text: String| {
        ui.horizontal_top(|ui| {
            ui.label(RichText::new(icon::WARNING).color(skin.danger));
            ui.add(egui::Label::new(RichText::new(text).small()).wrap());
        });
    };
    if cable.is_tight() {
        said(ui, trf("cable-tight", &[&crate::forms_answers::short(cable.tightest), &crate::forms_answers::short(cable.bend)]));
    }
    if moved {
        said(ui, tr("cable-moved"));
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button(format!("{}  {}", icon::ARROW_CLOCKWISE, tr("cable-again"))).on_hover_text(tr("cable-again-hint")).clicked() {
            app.run_command("lay_cable", json!({"cable": id}));
        }
        if ui.button(format!("{}  {}", icon::SLIDERS_HORIZONTAL, tr("cable-change"))).on_hover_text(tr("cable-change-hint")).clicked() {
            crate::forms::open_with(app, KEY, &json!({"cable": id, "from": cable.from, "to": cable.to, "diameter": cable.diameter, "bend": cable.bend, "gap": cable.gap}));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::{self, tests::settle};

    fn value(app: &App, name: &str) -> Value {
        let crate::forms::Body::Fields(_, v) = &app.form.as_ref().unwrap().body else { panic!() };
        v[name].clone()
    }

    #[test]
    fn a_cable_is_laid_between_boards_and_again_when_one_moved() {
        let (mut app, _) = crate::command::tests::app("cables");
        app.doc = Document::default();
        for (device, x) in [("raspberry-pi-4b", 0), ("arduino-uno-r3", 150)] {
            app.run_command("add_device", json!({"device": device, "position": [x, 0, 5]})).unwrap();
        }
        let boards: Vec<Id> = app.doc.parts.iter().map(|p| p.id).collect();
        app.selection = vec![boards[1], boards[0]];
        app.build_parts();
        forms::open(&mut app, KEY);
        assert_eq!((value(&app, "from")["board"].clone(), value(&app, "to")["board"].clone()), (json!(boards[1]), json!(boards[0])), "in the order they were clicked");

        // A click takes the connector beside it, or a spot on something else.
        let end = End { board: Some(boards[0]), connector: Some("USB-C power".into()), ..End::default() };
        let start = cables::start(&app.doc, &end).unwrap();
        let mouth = start.at - start.way.unwrap() * (start.plug - 1.0);
        assert_eq!(picked(&app.doc, mouth, Some(boards[0]), Some(DVec3::Z)), at_board(boards[0], "USB-C power"));
        assert_eq!(picked(&app.doc, DVec3::new(1.0, 2.0, 0.0), None, None), json!({"point": [1.0, 2.0, 0.0], "way": [0.0, 0.0, 1.0]}));
        app.form.as_mut().unwrap().pick = Some("to");
        forms::picked(&mut app, mouth, Some(boards[0]), Some(DVec3::Z));
        assert_eq!((value(&app, "to"), app.form.as_ref().unwrap().pick), (at_board(boards[0], "USB-C power"), None));

        settle(&mut app);
        let form = app.form.as_ref().unwrap();
        assert_eq!((form.wrong(&app), form.failed()), (None, None), "{} {}", value(&app, "from"), value(&app, "to"));
        forms::apply(&mut app);
        let id = app.doc.parts.iter().find(|p| Cable::of(&p.shape).is_some()).unwrap().id;
        let first = Cable::of(&app.doc.part(id).unwrap().shape).unwrap();
        assert!(first.length > 50.0 && !first.is_tight(), "{} mm, bends to {}", first.length, first.tightest);

        // Its own form changes it instead of adding another.
        forms::open_with(&mut app, KEY, &json!({"cable": id, "from": first.from, "to": first.to, "diameter": 6, "gap": first.gap}));
        settle(&mut app);
        forms::apply(&mut app);
        app.doc.part_mut(boards[1]).unwrap().transform.pos[0] += 40.0;
        app.run_command("lay_cable", json!({"cable": id})).unwrap();
        let now = Cable::of(&app.doc.part(id).unwrap().shape).unwrap();
        assert_eq!((app.doc.parts.len(), now.diameter), (3, 6.0));
        assert!(now.points[0][0] > first.points[0][0] + 39.0, "{:?}", now.points[0]);
    }
}
