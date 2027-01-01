//! The side panels: the parts list, the properties of the selection and the
//! motion controls. Where each one sits is the business of `dock`.

use std::collections::{BTreeMap, HashSet};

use eframe::egui::{self, Align, Layout, RichText, Ui};
use egui_phosphor::regular as icon;
use gp_kernel::form::Form;
use gp_kernel::materials;
use gp_kernel::profile::Profile;
use gp_kernel::scene::{Document, Id, JointKind, Part};
use gp_kernel::shape::{Fill, Shape};
use gp_kernel::sizes::{Field, Size as Num};
use serde::{Deserialize, Serialize};

use crate::app::{App, Flag, Mode, ToastKind};
use crate::dock::{Module, Place};
use crate::i18n::{tr, trf};
use crate::skin::CONTROL;
use crate::variables::Book;

const FLAGS: [Flag; 3] = [Flag::Hidden, Flag::Locked, Flag::SeeThrough];
/// With more parts than this the list gets a box to search in.
const FIND_FROM: usize = 10;
/// The height of a row of the list.
const ROW: f32 = 24.0;
/// What the Parts panel has above its list: heading, the row for all parts.
const LIST_HEAD: f32 = 96.0;
/// The least Properties is left with in a strip it shares with the list.
const PROPERTIES_ROOM: f32 = 200.0;
/// What is shown for a number that is not the same in every selected part.
const DASH: &str = "—";

/// What the panels remember from one start to the next.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    /// The sections of Properties the user opened or closed, by name.
    pub sections: BTreeMap<String, bool>,
    /// Motion is shown even when nothing in the project moves.
    pub motion_always: bool,
}

/// A line of the parts list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Part(Id),
    Group(Id),
}

struct Rename {
    row: Row,
    text: String,
    /// The field has just opened: it takes the keyboard, with the name marked.
    fresh: bool,
}

#[derive(Default)]
pub struct State {
    /// What is typed into the search box of the parts list.
    find: String,
    rename: Option<Rename>,
    /// The groups that are folded, each with the project it is in.
    folded: HashSet<(u64, Id)>,
    /// The parts whose row the pointer is on: lit up in the views.
    lit: Vec<Id>,
    /// What the views were drawn with last.
    lit_drawn: Vec<Id>,
    /// The height the list may take when it shares a strip with other panels.
    share: Option<f32>,
    /// The name being typed in Properties, and the parts it is for.
    name: Option<(Vec<Id>, String)>,
    /// Where the row of sizes was drawn, and the part of the panel in sight.
    #[cfg(test)]
    size_row: Option<(egui::Rect, egui::Rect)>,
}

impl State {
    /// Another project is on screen: a name that was being typed is not for
    /// its parts, which are numbered the same way.
    pub fn stop_typing(&mut self) {
        self.rename = None;
        self.name = None;
    }
}

/// The parts to light up in the views this frame.
pub fn take_lit(app: &mut App) -> Vec<Id> {
    app.panels.lit_drawn = std::mem::take(&mut app.panels.lit);
    app.panels.lit_drawn.clone()
}

/// Called by the dock before a strip of panels is drawn: with other panels
/// in the strip, the list scrolls inside its own share of `height`, so that
/// Properties stays in sight.
pub fn share_strip(app: &mut App, height: f32, strip: &[Module]) {
    let open = |m: Module| strip.contains(&m) && !app.settings.dock.slot(m).collapsed;
    // Half of a tall strip for the Parts panel; in a low one, what
    // leaves Properties room for the name and the size. The list has what
    // the heading and the row for all parts leave, and never under three rows.
    let panel = (height * 0.5).min(height - PROPERTIES_ROOM);
    app.panels.share = (open(Module::Parts) && open(Module::Properties)).then(|| (panel - LIST_HEAD).max(ROW * 3.0));
}

/// A panel was shown by hand from the Window menu: Motion then stays,
/// joints or not.
pub fn asked_for(app: &mut App, module: Module) {
    if module == Module::Motion {
        app.settings.panels.motion_always = true;
    }
}

/// What the Window menu offers for one panel besides its place: Motion
/// can be kept in sight when nothing moves yet.
pub fn window_choice(app: &mut App, ui: &mut Ui, module: Module) {
    if module == Module::Motion {
        crate::ui::checkbox(ui, &mut app.settings.panels.motion_always, tr("motion-always")).on_hover_text(tr("motion-always-hint"));
        ui.separator();
    }
}

/// Whether a part of this shape has a width, a depth and a height to type.
pub fn has_box_sizes(shape: &Shape) -> bool {
    [Num::Width, Num::Depth, Num::Height].iter().all(|n| n.of(shape).is_some())
}

/// Whether the Motion panel has anything to show, or was asked for.
pub fn motion_wanted(app: &App) -> bool {
    let out = matches!(app.settings.dock.slot(Module::Motion).place, Place::Float | Place::Window);
    !app.doc.joints.is_empty() || !app.doc.links.is_empty() || app.settings.panels.motion_always || out || app.moving_parts_layout()
}

// ---- groups ----------------------------------------------------------------

/// The group that is selected as a whole, if the selection is just that.
fn whole_group(app: &App) -> Option<Id> {
    let group = app.doc.part(*app.selection.first()?)?.group?;
    let free: Vec<Id> = app.doc.parts.iter().filter(|p| p.group == Some(group) && !p.locked).map(|p| p.id).collect();
    (free.len() == app.selection.len() && free.iter().all(|id| app.selection.contains(id))).then_some(group)
}

/// Put what is selected into one new group.
pub fn group_selection(app: &mut App) {
    let n = app.doc.groups.len() + 1;
    let ids = app.selection.clone();
    if let Some(group) = app.doc.group_parts(&ids, &trf("group-name", &[&n])) {
        let project = app.tab_uid();
        app.panels.folded.remove(&(project, group));
    }
}

/// Take what is selected out of its groups.
pub fn ungroup_selection(app: &mut App) {
    let ids = app.selection.clone();
    app.doc.ungroup_parts(&ids);
}

/// Parts that came together become one group: a gear set, a case and its
/// board. `before` is the project as it was.
pub fn group_new(app: &mut App, before: &Document, name: &str) {
    let new: Vec<Id> = app.doc.parts.iter().filter(|p| before.part(p.id).is_none() && p.group.is_none()).map(|p| p.id).collect();
    if new.len() > 1 {
        app.doc.group_parts(&new, name.trim_end_matches('…'));
    }
}

/// The same for what a form of the Add menu or the Library made, named
/// after the form, or after the board when it is a board with its case.
pub fn group_from_form(app: &mut App, before: &Document, key: &str) {
    let names: Vec<&str> = app.doc.parts.iter().filter(|p| before.part(p.id).is_none()).map(|p| p.name.as_str()).collect();
    let name = match key {
        "add-gear" => tr("group-gear-pair"),
        "add-device" if !shared_words(&names).is_empty() => shared_words(&names),
        _ => tr(key),
    };
    group_new(app, before, &name);
}

/// The words every one of the names begins with.
fn shared_words(names: &[&str]) -> String {
    let Some(first) = names.first() else { return String::new() };
    let mut same: Vec<&str> = first.split_whitespace().collect();
    for name in &names[1..] {
        let agree = same.iter().zip(name.split_whitespace()).take_while(|(a, b)| *a == b).count();
        same.truncate(agree);
    }
    same.join(" ")
}

/// Start typing a new name in the list: for the group when all of it is
/// selected, otherwise for the first part selected.
pub fn start_rename(app: &mut App) {
    let row = match (whole_group(app), app.selection.first()) {
        (Some(group), _) => Row::Group(group),
        (None, Some(id)) => Row::Part(*id),
        _ => return,
    };
    rename(app, row);
    // The list has to be in sight for it.
    app.settings.show_right_panel = true;
    if app.settings.dock.slot(Module::Parts).place == Place::Hidden {
        app.settings.dock.send_home(Module::Parts);
    }
    if app.settings.dock.slot(Module::Parts).collapsed {
        app.settings.dock.toggle_fold(Module::Parts);
    }
}

fn rename(app: &mut App, row: Row) {
    let text = match row {
        Row::Part(id) => app.doc.part(id).map(|p| p.name.clone()),
        Row::Group(id) => app.doc.groups.iter().find(|g| g.id == id).map(|g| g.name.clone()),
    };
    let Some(text) = text else { return };
    if let Row::Part(id) = row {
        // A part in a folded group has no row to type in.
        if let Some(group) = app.doc.part(id).and_then(|p| p.group) {
            let project = app.tab_uid();
            app.panels.folded.remove(&(project, group));
        }
    }
    app.panels.find.clear();
    app.panels.rename = Some(Rename { row, text, fresh: true });
}

/// The lines of the list: groups where their first part stands, with
/// their parts under them unless folded. `find` leaves only what has it in
/// its name, and shows that even in a folded group.
pub fn listed(doc: &Document, folded: impl Fn(Id) -> bool, find: &str) -> Vec<(Row, bool)> {
    let find = find.trim().to_lowercase();
    let hit = |name: &str| find.is_empty() || name.to_lowercase().contains(&find);
    let mut out = Vec::new();
    let mut seen: Vec<Id> = Vec::new();
    for part in &doc.parts {
        let Some(group) = part.group.and_then(|g| doc.groups.iter().find(|x| x.id == g)) else {
            if hit(&part.name) {
                out.push((Row::Part(part.id), false));
            }
            continue;
        };
        if seen.contains(&group.id) {
            continue;
        }
        seen.push(group.id);
        let all = hit(&group.name);
        let members: Vec<Id> = doc.parts.iter().filter(|p| p.group == Some(group.id) && (all || hit(&p.name))).map(|p| p.id).collect();
        if members.is_empty() {
            continue;
        }
        out.push((Row::Group(group.id), false));
        if find.is_empty() && folded(group.id) {
            continue;
        }
        out.extend(members.into_iter().map(|id| (Row::Part(id), true)));
    }
    out
}

// ---- the parts list --------------------------------------------------------

/// What a click in the list asks for, done once the list is drawn.
enum Act {
    Flag(Flag, Option<Vec<Id>>, bool),
    /// Select these; `true` adds them to the selection or takes them out.
    Pick(Vec<Id>, bool),
    /// The commands for these, as a list at the pointer.
    Menu(Vec<Id>, egui::Pos2),
    Rename(Row),
    Renamed(Row, String),
    Fold(Id),
    Problem(Id),
}

/// A switch in the parts list: the eye, the padlock or the see-through
/// box, lit when it differs from an ordinary part. `whose`: the part or the
/// group, none for all of them. True when clicked.
fn flag_button(app: &App, ui: &mut Ui, flag: Flag, on: bool, whose: Option<&str>) -> bool {
    let (glyph, key) = match (flag, on) {
        (Flag::Hidden, false) => (icon::EYE, "hide"),
        (Flag::Hidden, true) => (icon::EYE_SLASH, "show"),
        (Flag::Locked, false) => (icon::LOCK_KEY_OPEN, "lock"),
        (Flag::Locked, true) => (icon::LOCK_KEY, "unlock"),
        (Flag::SeeThrough, false) => (icon::CUBE, "see-through"),
        (Flag::SeeThrough, true) => (icon::CUBE_TRANSPARENT, "solid"),
    };
    let tip = tr(&format!("{}-{key}", if whose.is_none() { "parts-all" } else { "part" }));
    let ink = if on { app.skin.accent_2 } else { app.skin.muted };
    let response = ui.scope(|ui| {
        ui.spacing_mut().button_padding.x = 1.0;
        ui.add(egui::Button::new(RichText::new(glyph).color(ink)).frame(false))
    });
    let response = response.inner;
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, whose.map_or_else(|| tip.clone(), |w| crate::access::of(w, &tip))));
    response.on_hover_text(tip).clicked()
}

/// A small button that is only an icon, with a name for the screen reader.
pub fn icon_button(ui: &mut Ui, glyph: &str, ink: egui::Color32, name: &str) -> egui::Response {
    let response = ui.scope(|ui| {
        ui.spacing_mut().button_padding.x = 1.0;
        ui.add(egui::Button::new(RichText::new(glyph).color(ink)).frame(false))
    });
    let response = response.inner;
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    response.on_hover_text(name)
}

/// The mark beside a part that will not print as it is. Clicking it opens
/// the problem.
fn warning(app: &App, ui: &mut Ui, whose: &str, ids: &[Id], acts: &mut Vec<Act>) {
    let found = ids.iter().find_map(|id| {
        let broken = app.scene.built(*id).and_then(|b| b.solid.as_ref().err().cloned());
        let problem = crate::print::problem_of(app, *id);
        match (broken, problem) {
            (Some(e), _) => Some((*id, e, true)),
            (None, Some((text, fatal))) => Some((*id, text, fatal)),
            _ => None,
        }
    });
    let Some((id, text, fatal)) = found else { return };
    let ink = if fatal { app.skin.danger } else { app.skin.warning };
    if icon_button(ui, icon::WARNING, ink, &format!("{text}\n{}", tr("parts-problem-open"))).accessible_name(crate::access::of(whose, &text)).clicked() {
        acts.push(Act::Problem(id));
    }
}

/// The name of a row: a button that selects, or the field while the row is
/// being renamed. `ids` are the parts the row stands for.
fn name_cell(ui: &mut Ui, row: Row, text: RichText, selected: bool, ids: &[Id], renaming: &mut Option<Rename>, acts: &mut Vec<Act>, lit: &mut Vec<Id>) {
    if let Some(r) = renaming.as_mut().filter(|r| r.row == row) {
        let out = egui::TextEdit::singleline(&mut r.text).desired_width(f32::INFINITY).show(ui);
        let response = out.response.response;
        if std::mem::take(&mut r.fresh) {
            response.request_focus();
            response.scroll_to_me(None);
            let mut state = out.state;
            let end = egui::text::CCursor::new(r.text.chars().count());
            state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), end)));
            state.store(ui.ctx(), response.id);
        } else if response.lost_focus() || !response.has_focus() {
            // Esc gives the old name back; anything else keeps the new one.
            if !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                acts.push(Act::Renamed(row, r.text.clone()));
            }
            *renaming = None;
        }
        return;
    }
    let add = ui.input(|i| i.modifiers.shift || i.modifiers.command);
    let response = ui.add(egui::Button::selectable(selected, text).truncate());
    if response.double_clicked() {
        acts.push(Act::Rename(row));
    } else if response.clicked() {
        acts.push(Act::Pick(ids.to_vec(), add));
    }
    if response.secondary_clicked() {
        acts.push(Act::Menu(ids.to_vec(), response.interact_pointer_pos().unwrap_or(response.rect.left_bottom())));
    }
    if response.hovered() {
        lit.extend(ids);
    }
}

fn part_row(app: &App, ui: &mut Ui, part: &Part, inside: bool, renaming: &mut Option<Rename>, acts: &mut Vec<Act>, lit: &mut Vec<Id>) {
    ui.horizontal(|ui| {
        if inside {
            ui.add_space(14.0);
        }
        for flag in FLAGS {
            let on = App::has_flag(part, flag);
            if flag_button(app, ui, flag, on, Some(&part.name)) {
                acts.push(Act::Flag(flag, Some(vec![part.id]), !on));
            }
        }
        let (r, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
        ui.painter().rect_filled(r, 2.0, egui::Color32::from_rgb(part.color[0], part.color[1], part.color[2]));
        let selected = app.selection.contains(&part.id);
        let failed = app.scene.built(part.id).is_some_and(|b| b.solid.is_err());
        let mut text = RichText::new(&part.name);
        if failed {
            text = text.color(app.skin.danger);
        } else if part.locked || !part.visible {
            text = text.color(app.skin.muted);
        }
        // The mark stands at the right edge; the name has the rest.
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            warning(app, ui, &part.name, &[part.id], acts);
            let others = app.doc.linked_with(part.id);
            if !others.is_empty() && icon_button(ui, icon::EQUALS, app.skin.muted, &format!("{}\n{}", trf("linked-with", &[&others.len()]), tr("linked-select"))).accessible_name(crate::access::of(&part.name, &tr("linked-select"))).clicked() {
                acts.push(Act::Pick(std::iter::once(part.id).chain(others).collect(), false));
            }
            ui.with_layout(Layout::top_down_justified(Align::LEFT), |ui| name_cell(ui, Row::Part(part.id), text, selected, &[part.id], renaming, acts, lit));
        });
    });
}

fn group_row(app: &App, ui: &mut Ui, group: Id, folded: bool, renaming: &mut Option<Rename>, acts: &mut Vec<Act>, lit: &mut Vec<Id>) {
    let Some(name) = app.doc.groups.iter().find(|g| g.id == group).map(|g| g.name.clone()) else { return };
    let members: Vec<&Part> = app.doc.parts.iter().filter(|p| p.group == Some(group)).collect();
    let ids: Vec<Id> = members.iter().map(|p| p.id).collect();
    // With the number of parts: one of them often has the same name.
    let title = format!("{name}  ({})", ids.len());
    ui.horizontal(|ui| {
        let (glyph, key) = if folded { (icon::CARET_RIGHT, "group-unfold") } else { (icon::CARET_DOWN, "group-fold") };
        if icon_button(ui, glyph, app.skin.muted, &tr(key)).accessible_name(crate::access::of(&title, &tr(key))).clicked() {
            acts.push(Act::Fold(group));
        }
        for flag in FLAGS {
            let on = members.iter().all(|p| App::has_flag(p, flag));
            if flag_button(app, ui, flag, on, Some(&title)) {
                acts.push(Act::Flag(flag, Some(ids.clone()), !on));
            }
        }
        let free: Vec<Id> = members.iter().filter(|p| !p.locked).map(|p| p.id).collect();
        let selected = !free.is_empty() && free.iter().all(|id| app.selection.contains(id));
        let mut text = RichText::new(&title).strong();
        if free.is_empty() || members.iter().all(|p| !p.visible) {
            text = text.color(app.skin.muted);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            warning(app, ui, &title, &ids, acts);
            ui.with_layout(Layout::top_down_justified(Align::LEFT), |ui| name_cell(ui, Row::Group(group), text, selected, &ids, renaming, acts, lit));
        });
    });
}

pub fn parts(app: &mut App, ui: &mut Ui) {
    let share = app.panels.share.take();
    // Rows stand close, so that more parts are in sight at once.
    ui.spacing_mut().item_spacing.y = 2.0;
    ui.spacing_mut().interact_size.y = ROW;
    if app.doc.parts.is_empty() {
        ui.label(RichText::new(tr("parts-empty")).weak());
        return;
    }
    let mut acts: Vec<Act> = Vec::new();
    // The same three switches for every part at once.
    ui.horizontal(|ui| {
        for flag in FLAGS {
            let on = app.all_have(flag);
            if flag_button(app, ui, flag, on, None) {
                acts.push(Act::Flag(flag, None, !on));
            }
        }
        ui.label(RichText::new(tr("parts-all")).weak());
    });
    if app.doc.parts.len() > FIND_FROM || !app.panels.find.is_empty() {
        let hint = format!("{}  {}", icon::MAGNIFYING_GLASS, tr("parts-find"));
        ui.add(egui::TextEdit::singleline(&mut app.panels.find).hint_text(hint).desired_width(f32::INFINITY)).on_hover_text(tr("parts-find-hint")).accessible_name(tr("parts-find"));
    }
    ui.separator();
    let project = app.tab_uid();
    let rows = listed(&app.doc, |g| app.panels.folded.contains(&(project, g)), &app.panels.find);
    let mut renaming = app.panels.rename.take();
    let mut lit = Vec::new();
    let scroll = egui::ScrollArea::vertical().id_salt("parts-list").auto_shrink([false, true]).max_height(share.unwrap_or(f32::INFINITY));
    scroll.show(ui, |ui| {
        if rows.is_empty() {
            ui.label(RichText::new(tr("parts-find-none")).weak());
        }
        for (row, inside) in &rows {
            match row {
                Row::Group(group) => group_row(app, ui, *group, app.panels.folded.contains(&(project, *group)), &mut renaming, &mut acts, &mut lit),
                Row::Part(id) => {
                    if let Some(part) = app.doc.part(*id) {
                        part_row(app, ui, part, *inside, &mut renaming, &mut acts, &mut lit);
                    }
                }
            }
        }
        crate::access::follow(ui);
    });
    // A row that is gone (deleted, filtered away) cannot be renamed.
    app.panels.rename = renaming.filter(|r| rows.iter().any(|row| row.0 == r.row));
    if lit != app.panels.lit_drawn {
        ui.ctx().request_repaint();
    }
    app.panels.lit = lit;
    for act in acts {
        act_on(app, ui, act);
    }
}

fn act_on(app: &mut App, ui: &Ui, act: Act) {
    match act {
        Act::Flag(flag, ids, on) => app.set_flag(flag, ids.as_deref(), on),
        Act::Pick(ids, add) => pick(app, &ids, add),
        Act::Menu(ids, at) => {
            // What is under the pointer is what the commands are for.
            if !ids.iter().filter(|id| app.doc.part(**id).is_some_and(|p| !p.locked)).all(|id| app.selection.contains(id)) || app.selection.is_empty() {
                pick(app, &ids, false);
            }
            if !app.selection.is_empty() {
                crate::pie::open_list(app, at, ui.input(|i| i.time), ui.ctx().viewport_id());
            }
        }
        Act::Rename(row) => rename(app, row),
        Act::Renamed(row, text) => act_rename(app, row, &text),
        Act::Fold(group) => {
            let key = (app.tab_uid(), group);
            if !app.panels.folded.remove(&key) {
                app.panels.folded.insert(key);
            }
        }
        Act::Problem(id) => crate::print::show_problem(app, id),
    }
}

/// Give a part or a group the name that was typed. An empty one is not a
/// name: the old one stays.
fn act_rename(app: &mut App, row: Row, text: &str) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    match row {
        Row::Part(id) => {
            if let Some(p) = app.doc.part_mut(id).filter(|p| p.name != text) {
                p.name = text.to_owned();
            }
        }
        Row::Group(id) => {
            if let Some(g) = app.doc.groups.iter_mut().find(|g| g.id == id && g.name != text) {
                g.name = text.to_owned();
            }
        }
    }
}

/// Select parts from the list. Locked ones stay out of it.
fn pick(app: &mut App, ids: &[Id], add: bool) {
    let free: Vec<Id> = ids.iter().copied().filter(|id| app.doc.part(*id).is_some_and(|p| !p.locked)).collect();
    if free.is_empty() {
        app.toast(tr("part-is-locked"), ToastKind::Info);
        return;
    }
    if app.mode == Mode::Edit {
        // One other part is edited in its place; more than one ends editing.
        match free[..] {
            [id] if !add => {
                if app.focus != Some(id) {
                    app.enter_edit(id);
                }
                return;
            }
            _ => app.toggle_mode(),
        }
    }
    if !add {
        app.selection = free;
    } else if free.iter().all(|id| app.selection.contains(id)) {
        app.selection.retain(|id| !free.contains(id));
    } else {
        for id in free {
            if !app.selection.contains(&id) {
                app.selection.push(id);
            }
        }
    }
}

// ---- properties ------------------------------------------------------------

pub(crate) fn row(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.label(RichText::new(label).weak());
    ui.horizontal(add);
    ui.end_row();
}

/// A heading of Properties that opens and closes what is under it. What
/// the user chose is kept; `usual` is how it stands until then. Closed, it
/// says `what` is inside.
pub(crate) fn section(app: &mut App, ui: &mut Ui, key: &str, title: &str, usual: bool, what: impl FnOnce(&App) -> String) -> bool {
    let open = app.settings.panels.sections.get(key).copied().unwrap_or(usual);
    let what = if open { String::new() } else { what(app) };
    if crate::ui::fold_line(ui, open, title, &what) {
        app.settings.panels.sections.insert(key.to_owned(), !open);
        return !open;
    }
    open
}

/// The rarely used numbers of a section, behind "More".
fn more(app: &mut App, ui: &mut Ui, key: &str, what: &str) -> bool {
    ui.indent(key, |ui| section(app, ui, key, &tr("form-more"), false, |_| what.to_owned())).inner
}

/// What the closed sections of Properties say.
mod closed {
    use super::*;

    fn three(v: [f64; 3]) -> String {
        v.map(short).join(", ")
    }

    /// The parts, when all of them give the same answer.
    fn same(app: &App, ids: &[Id], say: impl Fn(&Part) -> String) -> String {
        let mut all = ids.iter().filter_map(|id| app.doc.part(*id)).map(say);
        let first = all.next().unwrap_or_default();
        if all.all(|s| s == first) { first } else { tr("what-differs") }
    }

    pub fn copies(app: &App, ids: &[Id]) -> String {
        match ids {
            [id] if !app.doc.linked_with(*id).is_empty() => trf("linked-with", &[&app.doc.linked_with(*id).len()]),
            _ if ids.iter().any(|id| app.doc.part(*id).is_some_and(|p| p.alike.is_some())) => tr("linked-some"),
            _ => tr("what-copies"),
        }
    }

    pub fn size(app: &App, ids: &[Id]) -> String {
        app.scene.bounds(&app.doc, Some(ids)).map_or(String::new(), |(lo, hi)| crate::measure!("{} mm", (hi - lo).to_array().map(short).join(" × ")))
    }

    pub fn inside(app: &App, ids: &[Id]) -> String {
        same(app, ids, |p| match p.fill {
            Fill::Solid => tr("fill-solid"),
            Fill::Shell { wall, .. } => crate::measure!("{} · {} {} mm", tr("fill-hollow"), tr("label-wall"), short(wall)),
        })
    }

    pub fn position(app: &App, ids: &[Id]) -> String {
        same(app, ids, |p| {
            let turned = p.transform.rot_deg;
            let at = crate::measure!("{} mm", three(p.transform.pos));
            if turned == [0.0; 3] { at } else { format!("{at} · {}°", three(turned)) }
        })
    }

    pub fn form(app: &App, ids: &[Id]) -> String {
        let plain = Form::default();
        same(app, ids, |p| {
            let used: Vec<String> = FORM_ROWS.iter().filter(|r| (r.get)(&p.form) != (r.get)(&plain)).map(|r| tr(r.key)).collect();
            if used.is_empty() { tr("what-none") } else { used.join(" · ") }
        })
    }

    pub fn joint(app: &App, id: Id) -> String {
        let own: Vec<String> = app.doc.joints.iter().filter(|j| j.part == id).map(|j| {
            let (name, unit) = if j.kind == JointKind::Hinge { ("joint-hinge", "°") } else { ("joint-slider", " mm") };
            if j.limited { crate::measure!("{} {}…{}{unit}", tr(name), short(j.min), short(j.max)) } else { tr(name) }
        }).collect();
        if own.is_empty() { tr("what-none") } else { own.join(" · ") }
    }

    pub fn material(app: &App, ids: &[Id]) -> String {
        same(app, ids, |p| p.material.as_deref().and_then(materials::find).map_or_else(|| tr("material-none"), |m| m.name.to_owned()))
    }

    pub fn measured(app: &App, ids: &[Id]) -> String {
        let volume: f64 = ids.iter().filter_map(|id| app.scene.built(*id)).map(|b| b.report.volume).sum();
        crate::measure!("{} cm³", short(volume / 1000.0))
    }
}

/// How a number is typed and shown.
#[derive(Clone, Copy)]
pub struct Look {
    unit: &'static str,
    speed: f64,
    low: f64,
    high: f64,
    decimals: usize,
}

const MM: Look = Look { unit: "", speed: 0.1, low: 0.0, high: 100_000.0, decimals: 3 };
pub const PLACE: Look = Look { unit: "", speed: 0.1, low: -1.0e9, high: 1.0e9, decimals: 3 };
pub const TURN: Look = Look { unit: "°", speed: 1.0, low: -1.0e9, high: 1.0e9, decimals: 3 };
const COUNT: Look = Look { unit: " ", speed: 0.1, low: 3.0, high: 360.0, decimals: 0 };

/// One number for every selected part: the value when they agree, a dash
/// when they differ. Gives the new value when it was typed or dragged; a
/// typed one counts when Enter is pressed or the field is left, so that it
/// is one step to undo.
fn shared(ui: &mut Ui, width: f32, values: &[f64], look: Look, prefix: &str, tip: &str) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    one_number(ui, width, values, look, prefix, tip, None).0
}

/// The same for a number that can follow a formula.
#[allow(clippy::too_many_arguments)]
fn linked(ui: &mut Ui, book: &mut Book, field: Field, width: f32, values: &[f64], look: Look, prefix: &str, tip: &str) -> Option<f64> {
    let mut out = None;
    let (_, named) = book.show(ui, field, |ui, formula, editing| {
        let (v, response) = one_number(ui, width, values, look, prefix, tip, formula.map(|f| (f, editing)));
        out = v;
        response
    });
    out.filter(|_| !named)
}

fn one_number(ui: &mut Ui, width: f32, values: &[f64], look: Look, prefix: &str, tip: &str, formula: Option<(&str, bool)>) -> (Option<f64>, egui::Response) {
    let first = values.first().copied().unwrap_or_default();
    let mixed = values.iter().any(|x| (x - first).abs() > 1e-9);
    // Behind the dash is a value nobody types, so that every typed one
    // counts, also the one the first part has already.
    let mut v = if mixed { f64::MIN_POSITIVE } else { first };
    // Dragging a dash would put all parts in one place at the first touch,
    // and dragging what follows a formula would end that by accident.
    let speed = if mixed || formula.is_some() { 0.0 } else { look.speed };
    let mut field = crate::number::in_unit(&mut v, look.unit).speed(speed).range(look.low..=look.high).clamp_existing_to_range(false).max_decimals(look.decimals).update_while_editing(false);
    field = match (prefix.is_empty(), formula.is_some()) {
        (true, false) => field,
        (false, false) => field.prefix(format!("{prefix} ")),
        (true, true) => field.prefix("= "),
        (false, true) => field.prefix(format!("{prefix} = ")),
    };
    if !look.unit.trim().is_empty() && !mixed {
        field = field.suffix(crate::i18n::units(look.unit));
    }
    // No zeros after the last digit that says something.
    let decimals = look.decimals;
    let typed = formula.filter(|f| f.1).map(|f| f.0.to_owned());
    field = field.custom_formatter(move |v, _| match &typed {
        Some(text) => text.clone(),
        None if mixed => DASH.to_owned(),
        None => trimmed(v, decimals),
    });
    let response = ui.add_sized([width, CONTROL], field);
    let response = if tip.is_empty() { response } else { response.on_hover_text(tip) };
    // "W" is enough to see; read aloud it is "Width".
    let response = if tip.is_empty() || prefix.is_empty() { response } else { response.accessible_name(tip) };
    (response.changed().then_some(v), response)
}

/// The width of each of `n` fields side by side, with room for `tail`.
/// None when they would be too narrow to read: then they stand in a column.
fn thirds(ui: &Ui, n: usize, tail: f32) -> Option<f32> {
    let gap = ui.spacing().item_spacing.x;
    let each = ((ui.available_width() - tail - gap * n as f32) / n.max(1) as f32).min(110.0);
    (each >= 58.0).then_some(each)
}

/// Fields side by side when there is room, one under the other when not.
fn side_by_side(ui: &mut Ui, n: usize, unit: &str, mut field: impl FnMut(&mut Ui, usize, f32)) {
    let tail = if unit.is_empty() { 0.0 } else { 26.0 };
    match thirds(ui, n, tail) {
        Some(each) => {
            ui.horizontal(|ui| {
                for i in 0..n {
                    field(ui, i, each);
                }
                if !unit.is_empty() {
                    ui.label(RichText::new(crate::i18n::units(unit)).weak());
                }
            });
        }
        None => {
            let wide = ui.available_width().min(160.0);
            for i in 0..n {
                field(ui, i, wide);
            }
        }
    }
}

/// X, Y and Z of every selected part in one row.
pub fn xyz(ui: &mut Ui, values: &[[f64; 3]], look: Look, unit: &str) -> Option<(usize, f64)> {
    let mut changed = None;
    side_by_side(ui, 3, unit, |ui, axis, width| {
        let all: Vec<f64> = values.iter().map(|v| v[axis]).collect();
        if let Some(v) = shared(ui, width, &all, look, ["X", "Y", "Z"][axis], "") {
            changed = Some((axis, v));
        }
    });
    changed
}

/// The same for a place or a turn that can follow formulas.
pub fn xyz_linked(ui: &mut Ui, book: &mut Book, field: fn(usize) -> Field, values: &[[f64; 3]], look: Look, unit: &str) -> Option<(usize, f64)> {
    let mut changed = None;
    side_by_side(ui, 3, unit, |ui, axis, width| {
        let all: Vec<f64> = values.iter().map(|v| v[axis]).collect();
        if let Some(v) = linked(ui, book, field(axis), width, &all, look, ["X", "Y", "Z"][axis], "") {
            changed = Some((axis, v));
        }
    });
    changed
}

/// Three plain numbers in one row, for the copies.
fn vec3(ui: &mut Ui, v: &mut [f64; 3], look: Look, unit: &str) {
    if let Some((axis, value)) = xyz(ui, &[*v], look, unit) {
        v[axis] = value;
    }
}

/// Where a number stands in the Size section.
#[derive(PartialEq)]
enum Rank {
    /// In the one row at the top, with a letter before it.
    Main,
    /// On a line of its own, with its name.
    Named,
    /// Under More.
    Rare,
}

/// How a size is shown and typed.
trait Typed {
    fn rank(self) -> Rank;
    /// The name, and the letter that stands for it in a row.
    fn keys(self) -> (&'static str, &'static str);
    fn look(self) -> Look;
}

/// The sizes Properties can show for several parts at once.
const NUMS: [Num; 12] = [Num::Width, Num::Depth, Num::Diameter, Num::Height, Num::Length, Num::Corner, Num::Line, Num::Sides, Num::TopDiameter, Num::Taper, Num::Twist, Num::Segments];

impl Typed for Num {
    fn rank(self) -> Rank {
        match self {
            Num::Width | Num::Depth | Num::Diameter | Num::Height | Num::Length => Rank::Main,
            Num::Corner | Num::Line | Num::Sides | Num::TopDiameter => Rank::Named,
            _ => Rank::Rare,
        }
    }

    fn keys(self) -> (&'static str, &'static str) {
        match self {
            Num::Width => ("label-width", "size-w"),
            Num::Depth => ("label-depth", "size-d"),
            Num::Diameter => ("label-diameter", "size-dia"),
            Num::Height => ("label-height", "size-h"),
            Num::Length => ("label-length", "size-l"),
            Num::Corner => ("label-corner", ""),
            Num::Line => ("label-wall", ""),
            Num::Sides => ("label-sides", ""),
            Num::TopDiameter => ("label-top-diameter", ""),
            Num::Taper => ("label-taper", ""),
            Num::Twist => ("label-twist", ""),
            Num::Segments => ("label-segments", ""),
            Num::Bore => ("gear-bore", ""),
            Num::Thickness => ("gear-thickness", ""),
            Num::TextSize => ("label-size", ""),
            Num::Teeth => ("gear-teeth", ""),
            Num::Module => ("gear-module", ""),
        }
    }

    fn look(self) -> Look {
        match self {
            Num::Sides => Look { high: 64.0, ..COUNT },
            Num::Segments => COUNT,
            Num::Taper => Look { unit: " ", speed: 0.01, low: 0.0, high: 2.0, decimals: 2 },
            Num::Twist => Look { low: -100_000.0, high: 100_000.0, ..TURN },
            _ => MM,
        }
    }
}

/// The numbers every one of the parts has, in the order they are shown.
/// The sizes of a shape by the names they have in Properties.
pub fn numbers(shape: &Shape) -> Vec<(&'static str, f64)> {
    Num::ALL.iter().filter_map(|n| Some((n.keys().0, n.of(shape)?))).collect()
}

/// The name of a size in Properties.
pub fn name_of(size: Num) -> &'static str {
    size.keys().0
}

/// The sizes of one shape, to be typed.
pub fn sizes_of(ui: &mut Ui, book: &mut Book, shape: &mut Shape) {
    let nums: Vec<Num> = NUMS.into_iter().filter(|n| n.of(shape).is_some()).collect();
    let main: Vec<Num> = nums.iter().copied().filter(|n| n.rank() == Rank::Main).collect();
    if !main.is_empty() {
        side_by_side(ui, main.len(), "mm", |ui, i, width| {
            let (name, letter) = main[i].keys();
            let old = main[i].of(shape).unwrap_or_default();
            if let Some(v) = linked(ui, book, Field::Size(main[i]), width, &[old], MM, &tr(letter), &tr(name)) {
                main[i].set(shape, v);
            }
        });
    }
    for num in nums.into_iter().filter(|n| n.rank() == Rank::Named) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr(num.keys().0)).weak());
            let look = num.look();
            let look = if look.unit.is_empty() { Look { unit: " mm", ..look } } else { look };
            if let Some(v) = linked(ui, book, Field::Size(num), 96.0, &[num.of(shape).unwrap_or_default()], look, "", "") {
                num.set(shape, v);
            }
        });
    }
}

fn shared_nums(doc: &Document, ids: &[Id]) -> Vec<Num> {
    let shapes: Vec<&Shape> = ids.iter().filter_map(|id| doc.part(*id)).map(|p| &p.shape).collect();
    NUMS.into_iter().filter(|n| !shapes.is_empty() && shapes.iter().all(|s| n.of(s).is_some())).collect()
}

/// Give a number to every one of the parts.
fn set_num(doc: &mut Document, ids: &[Id], num: Num, v: f64) {
    for p in doc.parts.iter_mut().filter(|p| ids.contains(&p.id)) {
        num.set(&mut p.shape, v);
    }
}

fn values(doc: &Document, ids: &[Id], num: Num) -> Vec<f64> {
    ids.iter().filter_map(|id| doc.part(*id)).filter_map(|p| num.of(&p.shape)).collect()
}

/// Name and colour: always the first line.
fn name_and_colour(app: &mut App, ui: &mut Ui, ids: &[Id]) {
    let parts: Vec<&Part> = ids.iter().filter_map(|id| app.doc.part(*id)).collect();
    let Some(first) = parts.first() else { return };
    let same = parts.iter().all(|p| p.name == first.name);
    let shown = if same { first.name.clone() } else { String::new() };
    let mixed_colour = parts.iter().any(|p| p.color != first.color);
    let mut color = first.color;
    let mut text = match &app.panels.name {
        Some((whose, text)) if whose == ids => text.clone(),
        _ => shown.clone(),
    };
    ui.horizontal(|ui| {
        let room = (ui.available_width() - ui.spacing().interact_size.x - ui.spacing().item_spacing.x).max(60.0);
        let field = egui::TextEdit::singleline(&mut text).hint_text(if same { tr("props-name") } else { DASH.to_owned() }).desired_width(room);
        let response = ui.add(field).on_hover_text(tr("props-name"));
        if response.changed() || response.has_focus() {
            app.panels.name = Some((ids.to_vec(), text.clone()));
        }
        // The name counts when the field is left, so it is one step to undo.
        if response.lost_focus() || !response.has_focus() {
            if let Some((whose, typed)) = app.panels.name.take() {
                let typed = typed.trim().to_owned();
                let kept = ui.input(|i| i.key_pressed(egui::Key::Escape)) || typed.is_empty() || (whose == ids && typed == shown);
                if !kept {
                    for p in app.doc.parts.iter_mut().filter(|p| whose.contains(&p.id)) {
                        p.name = typed.clone();
                    }
                }
            }
        }
        let swatch = ui.color_edit_button_srgb(&mut color).on_hover_text(tr("props-colour"));
        swatch.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ColorWell, true, tr("props-colour")));
        if mixed_colour {
            ui.painter().text(swatch.rect.center(), egui::Align2::CENTER_CENTER, DASH, app.skin.font(13.0), app.skin.text);
        }
        if swatch.changed() {
            for p in app.doc.parts.iter_mut().filter(|p| ids.contains(&p.id)) {
                p.color = color;
            }
        }
    });
    if ids.len() > 1 {
        ui.label(RichText::new(trf("props-many", &[&ids.len()])).weak().small());
    }
}

/// The measured size of the parts together, for those that have no sizes
/// of their own to type.
fn measured_size(app: &App, ui: &mut Ui, ids: &[Id]) {
    if let Some((lo, hi)) = app.scene.bounds(&app.doc, Some(ids)) {
        let s = hi - lo;
        ui.label(RichText::new(crate::measure!("{} × {} × {} mm", short(s.x), short(s.y), short(s.z))).monospace()).on_hover_text(tr("props-size-measured"));
    }
}

/// A measured number: two decimals at most, and no zeros after them.
fn short(v: f64) -> String {
    trimmed(v, 2)
}

/// A number with at most `decimals` digits after the point and no zeros
/// at its end.
pub fn trimmed(v: f64, decimals: usize) -> String {
    let text = format!("{v:.decimals$}");
    let text = if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.') } else { &text };
    if text == "-0" { "0".into() } else { text.to_owned() }
}

/// A number with its name before it, on a line of its own.
fn named_num(app: &mut App, ui: &mut Ui, book: &mut Book, ids: &[Id], num: Num) {
    let all = values(&app.doc, ids, num);
    let look = num.look();
    ui.label(RichText::new(tr(num.keys().0)).weak());
    let unit = if look.unit.is_empty() { Look { unit: " mm", ..look } } else { look };
    let hint = if num == Num::Segments { tr("hint-segments") } else { String::new() };
    if let Some(v) = linked(ui, book, Field::Size(num), 96.0, &all, unit, "", &hint) {
        set_num(&mut app.doc, ids, num, v);
    }
    ui.end_row();
}

pub(crate) fn size(app: &mut App, ui: &mut Ui, ids: &[Id]) {
    // A path chooses its shape here, and stands on the plate again when it
    // has become thicker.
    let paths: Vec<Part> = ids.iter().filter_map(|id| app.doc.part(*id)).filter(|p| matches!(p.shape, Shape::Path(_))).cloned().collect();
    if !paths.is_empty() && paths.len() == ids.len() {
        crate::path_fields::shapes(app, ui);
    }
    let paths: Vec<Part> = paths.iter().filter_map(|p| app.doc.part(p.id).cloned()).collect();
    let mut book = Book::of(&app.doc, ids, &[]);
    let nums = shared_nums(&app.doc, ids);
    let main: Vec<Num> = nums.iter().copied().filter(|n| n.rank() == Rank::Main).collect();
    if main.is_empty() {
        measured_size(app, ui, ids);
    } else {
        let mut changed = None;
        let _row = ui.scope(|ui| {
            side_by_side(ui, main.len(), "mm", |ui, i, width| {
                let (name, letter) = main[i].keys();
                if let Some(v) = crate::start::seen_in(ui, name, |ui| linked(ui, &mut book, Field::Size(main[i]), width, &values(&app.doc, ids, main[i]), MM, &tr(letter), &tr(name))) {
                    changed = Some((main[i], v));
                }
            });
        });
        #[cfg(test)]
        {
            app.panels.size_row = Some((_row.response.rect, ui.clip_rect()));
        }
        if let Some((num, v)) = changed {
            set_num(&mut app.doc, ids, num, v);
        }
    }
    let named: Vec<Num> = nums.iter().copied().filter(|n| n.rank() == Rank::Named).collect();
    if !named.is_empty() {
        egui::Grid::new("props_named").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            for num in named {
                named_num(app, ui, &mut book, ids, num);
            }
        });
    }
    crate::remake::button(app, ui);
    if let [id] = ids[..] {
        own_fields(app, ui, &mut book, id);
        crate::pieces::section(app, ui, id);
        if crate::pieces::chosen(app).is_none() && crate::outline::candidate(app) == Some(id) && ui.button(format!("{}  {}", icon::BEZIER_CURVE, tr("modify-outline"))).clicked() {
            crate::outline::open(app);
        }
        crate::gear_match::of_part(app, ui, id);
        crate::springs::fields(app, ui, id);
        crate::follows::belt_section(app, ui, id);
        crate::fit_fields::of_part(app, ui, id);
        crate::plugs::section(app, ui, id);
        crate::cables::section(app, ui, id);
    }
    bolt_buttons(app, ui, ids);
    crate::components::seat_button(app, ui, ids);
    if let [id] = ids[..] {
        crate::follows::seat_choice(app, ui, id);
    }
    crate::gear_match::button(app, ui, ids);
    let rare: Vec<Num> = nums.iter().copied().filter(|n| n.rank() == Rank::Rare).collect();
    let text = matches!(ids, [id] if app.doc.part(*id).is_some_and(|p| matches!(p.shape, Shape::Text { .. })));
    if (!rare.is_empty() || text) && more(app, ui, "size-more", &rare_names(&rare, text)) {
        ui.indent("size-rare", |ui| {
            egui::Grid::new("props_rare").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                for num in rare {
                    named_num(app, ui, &mut book, ids, num);
                }
                if let [id] = ids[..] {
                    text_style(app, ui, id);
                }
            });
        });
    }
    book.write(app, ids, &[]);
    for before in paths {
        let now = app.doc.part(before.id).map(|p| (p.fill, p.shape.clone()));
        let Some((fill, Shape::Path(path))) = now.filter(|n| n.1 != before.shape) else { continue };
        // What cannot be built says so below, as with every part.
        if let (Ok(next), Some(part)) = (gp_kernel::paths::changed(&before, path, fill, &app.fonts), app.doc.part_mut(before.id)) {
            part.transform = next.transform;
        }
    }
}

/// The names of what stands under More in Size.
fn rare_names(rare: &[Num], text: bool) -> String {
    let mut keys: Vec<&str> = rare.iter().map(|n| n.keys().0).collect();
    if text {
        keys.extend(["label-text-bevel", "label-text-round", "label-text-weight", "label-text-bend"]);
    }
    crate::ui::names(&keys)
}

/// What only one kind of part has: the words of a text, the teeth of a
/// gear, the facts about a board.
fn own_fields(app: &mut App, ui: &mut Ui, book: &mut Book, id: Id) {
    let printer = app.settings.print.conditions();
    let fonts = &app.fonts;
    let Some(part) = app.doc.parts.iter_mut().find(|p| p.id == id) else { return };
    let quiet = |ui: &mut Ui, text: String| drop(ui.label(RichText::new(text).weak()));
    if crate::components::facts(ui, part) {
        return;
    }
    match &mut part.shape {
        Shape::Extrude { profile: Profile::Polygon { points }, .. } => quiet(ui, format!("{}: {}", tr("label-points"), points.len())),
        Shape::Path(path) => crate::path_fields::own(ui, path),
        Shape::Hull { points } => quiet(ui, format!("{}: {}", tr("label-points"), points.len())),
        Shape::Extrude { profile: Profile::Path { points, closed, .. }, .. } => {
            ui.horizontal(|ui| {
                crate::ui::checkbox(ui, closed, tr("label-closed"));
                quiet(ui, format!("{}: {}", tr("label-points"), points.len()));
            });
        }
        Shape::Text { text, font, size, height, .. } => {
            ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY));
            egui::ComboBox::from_id_salt("font").selected_text(font.clone()).width(ui.available_width().min(220.0)).show_ui(ui, |ui| {
                for name in fonts.names() {
                    ui.selectable_value(font, name.to_owned(), name);
                }
            });
            egui::Grid::new("props_text").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                row(ui, &tr("label-size"), |ui| drop(book.mm(ui, Field::Size(Num::TextSize), size)));
                row(ui, &tr("label-text-thickness"), |ui| drop(book.mm(ui, Field::Size(Num::Thickness), height).on_hover_text(tr("hint-text-thickness"))));
            });
        }
        Shape::Gear(spec) => {
            if crate::gear_form::fields(ui, book, spec, &printer) {
                use gp_kernel::fits::{By, Fit, FitNote, Kind};
                let (plain, gap, inside) = (spec.shaft.is_plain(), spec.shaft.clearance, Some(spec.bore));
                part.fits.retain(|n| n.place != Kind::Bore.id());
                if !plain {
                    part.fits.push(FitNote { place: Kind::Bore.id().into(), fit: Fit::Snug, gap, by: By::Named, inside });
                }
            }
        }
        // Its length stands with the sizes above.
        Shape::Fastener(spec) => crate::library::fastener_fields(ui, spec, false),
        Shape::Hole { spec, .. } => quiet(ui, format!("{}: {}", tr("fastener-size"), spec.size.name())),
        Shape::Fixed(mesh) => quiet(ui, format!("{}: {}", tr("props-mesh"), trf("props-fixed-counts", &[&mesh.tris.len()]))),
        Shape::Device(device) => crate::library::device_facts(ui, device),
        Shape::FlexCup(cup) => {
            quiet(ui, trf("cup-facts", &[&cup.teeth, &crate::forms_answers::short(cup.module)]));
            let mut round = !cup.bent;
            if crate::ui::checkbox(ui, &mut round, tr("cup-round")).on_hover_text(tr("cup-round-hint")).changed() {
                cup.bent = !round;
            }
        }
        Shape::Mesh(mesh) => {
            quiet(ui, format!("{}: {}", tr("props-mesh"), trf("props-mesh-counts", &[&mesh.vertices().len(), &mesh.edges().len(), &mesh.faces().len()])));
            ui.label(RichText::new(tr("props-mesh-hint")).weak().small());
        }
        _ => {}
    }
}

/// A bolt cuts the hole it needs: into the other selected parts, or, alone,
/// into what it passes through.
fn bolt_buttons(app: &mut App, ui: &mut Ui, ids: &[Id]) {
    if !ids.iter().any(|id| crate::library::is_bolt(app, *id)) {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button(format!("{}  {}", icon::NUT, tr("bolt-cut-thread"))).on_hover_text(tr("bolt-cut-thread-hint")).clicked() {
            crate::library::cut_fastener_holes(app, true);
        }
        if ui.button(tr("bolt-cut-clearance")).on_hover_text(tr("bolt-cut-clearance-hint")).clicked() {
            crate::library::cut_fastener_holes(app, false);
        }
    });
}

/// The finer points of a text: bevel, roundness, weight and bending.
fn text_style(app: &mut App, ui: &mut Ui, id: Id) {
    let Some(Shape::Text { style, .. }) = app.doc.part_mut(id).map(|p| &mut p.shape) else { return };
    let small = |ui: &mut Ui, key: &str, hint: &str, value: &mut f64, low: f64| {
        row(ui, &tr(key), |ui| drop(ui.add(crate::number::mm(value).speed(0.05).range(low..=20.0).max_decimals(2).suffix(crate::i18n::units(" mm"))).on_hover_text(tr(hint))));
    };
    small(ui, "label-text-bevel", "hint-text-bevel", &mut style.bevel, 0.0);
    small(ui, "label-text-round", "hint-text-round", &mut style.round, 0.0);
    small(ui, "label-text-weight", "hint-text-weight", &mut style.weight, -5.0);
    ui.label(RichText::new(tr("label-text-bend")).weak());
    ui.vertical(|ui| {
        for (axis, hint) in ["hint-text-bend-x", "hint-text-bend-y", "hint-text-bend-z"].into_iter().enumerate() {
            ui.add(crate::number::plain(&mut style.bend[axis]).speed(1.0).range(-360.0..=360.0).max_decimals(0).prefix(["X ", "Y ", "Z "][axis]).suffix("°")).on_hover_text(tr(hint));
        }
    });
    ui.end_row();
}

/// Solid, or hollow with its wall.
fn inside(app: &mut App, ui: &mut Ui, ids: &[Id]) {
    let fills: Vec<Fill> = ids.iter().filter_map(|id| app.doc.part(*id)).map(|p| p.fill).collect();
    let hollow = |f: &Fill| matches!(f, Fill::Shell { .. });
    let (all_solid, all_hollow) = (fills.iter().all(|f| !hollow(f)), fills.iter().all(hollow));
    let shells: Vec<(f64, bool, f64)> = fills.iter().filter_map(|f| if let Fill::Shell { wall, open_top, infill } = f { Some((*wall, *open_top, *infill)) } else { None }).collect();
    let mut to: Option<Fill> = None;
    // A pipe has two ends and no top.
    let ends = ids.iter().filter_map(|id| app.doc.part(*id)).all(|p| matches!(&p.shape, Shape::Path(path) if path.section != gp_kernel::paths::Section::Filled));
    // What is typed for the hollow ones, by the place it has in a shell.
    let mut book = Book::of(&app.doc, ids, &[]);
    let mut wall = None;
    let mut open = None;
    let mut infill = None;
    ui.horizontal(|ui| {
        if ui.selectable_label(all_solid, tr("fill-solid")).clicked() && !all_solid {
            to = Some(Fill::Solid);
        }
        if crate::start::seen(ui.selectable_label(all_hollow, tr("fill-hollow")), "fill-hollow").clicked() && !all_hollow {
            to = Some(Fill::Shell { wall: 1.6, open_top: true, infill: 0.0 });
        }
    });
    if !shells.is_empty() {
        ui.horizontal_wrapped(|ui| {
            let walls: Vec<f64> = shells.iter().map(|s| s.0).collect();
            wall = crate::start::seen_in(ui, "label-wall", |ui| linked(ui, &mut book, Field::Wall, 96.0, &walls, Look { unit: " mm", ..MM }, &tr("label-wall"), ""));
            if walls.iter().any(|w| *w < 0.8) {
                ui.label(RichText::new(icon::WARNING).color(app.skin.warning)).on_hover_text(tr("hint-thin-wall"));
            }
            let mut on = shells[0].1;
            let mixed = shells.iter().any(|s| s.1 != on);
            let tick = ui.scope(|ui| {
                let v = ui.visuals_mut();
                v.widgets.inactive.bg_stroke = v.widgets.hovered.bg_stroke;
                v.widgets.inactive.bg_fill = v.extreme_bg_color;
                ui.add(egui::Checkbox::new(&mut on, tr(if ends { "path-open-ends" } else { "label-open-top" })).indeterminate(mixed))
            });
            if tick.inner.changed() {
                open = Some(on || mixed);
            }
        });
    }
    if !shells.is_empty() && more(app, ui, "inside-more", &tr("label-infill")) {
        ui.indent("inside-rare", |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("label-infill")).weak());
                let shares: Vec<f64> = shells.iter().map(|s| s.2 * 100.0).collect();
                if let Some(v) = shared(ui, 96.0, &shares, Look { unit: " %", speed: 1.0, low: 0.0, high: 100.0, decimals: 0 }, "", &tr("hint-infill")) {
                    infill = Some(v / 100.0);
                }
            });
        });
    }
    for p in app.doc.parts.iter_mut().filter(|p| ids.contains(&p.id)) {
        // A part that is hollow already keeps its wall.
        if let Some(fill) = to.filter(|f| !(hollow(f) && hollow(&p.fill))) {
            p.fill = fill;
        }
        if let Fill::Shell { wall: w, open_top: o, infill: i } = &mut p.fill {
            *w = wall.unwrap_or(*w);
            *o = open.unwrap_or(*o);
            *i = infill.unwrap_or(*i);
        }
    }
    book.write(app, ids, &[]);
}

/// Where the parts are and how they are turned.
fn position(app: &mut App, ui: &mut Ui, ids: &[Id]) {
    let places: Vec<[f64; 3]> = ids.iter().filter_map(|id| app.doc.part(*id)).map(|p| p.transform.pos).collect();
    let turns: Vec<[f64; 3]> = ids.iter().filter_map(|id| app.doc.part(*id)).map(|p| p.transform.rot_deg).collect();
    let mut book = Book::of(&app.doc, ids, &[]);
    let moved = xyz_linked(ui, &mut book, Field::Place, &places, PLACE, "mm");
    ui.label(RichText::new(tr("props-rotation")).weak().small());
    let turned = xyz_linked(ui, &mut book, Field::Turn, &turns, TURN, "");
    for p in app.doc.parts.iter_mut().filter(|p| ids.contains(&p.id)) {
        if let Some((axis, v)) = moved {
            p.transform.pos[axis] = v;
        }
        if let Some((axis, v)) = turned {
            p.transform.rot_deg[axis] = v;
        }
    }
    book.write(app, ids, &[]);
}

const PERCENT: Look = Look { unit: "%", speed: 1.0, low: 1.0, high: 10_000.0, decimals: 2 };

/// One line of the Scale and bend section: its name, the letters before its
/// fields, how they are typed, and where the numbers are kept.
struct FormRow {
    key: &'static str,
    letters: &'static [&'static str],
    look: Look,
    get: fn(&Form) -> Vec<f64>,
    set: fn(&mut Form, usize, f64),
}

const XYZ: &[&str] = &["X", "Y", "Z"];
const FORM_ROWS: [FormRow; 6] = [
    FormRow { key: "form-scale", letters: XYZ, look: PERCENT, get: |f| f.scale.map(|v| v * 100.0).to_vec(), set: |f, i, v| f.scale[i] = v / 100.0 },
    FormRow { key: "form-tilt", letters: &["X", "Y"], look: Look { low: -75.0, high: 75.0, decimals: 1, ..TURN }, get: |f| f.tilt.to_vec(), set: |f, i, v| f.tilt[i] = v },
    FormRow { key: "form-twist-all", letters: XYZ, look: Look { low: -1440.0, high: 1440.0, decimals: 1, ..TURN }, get: |f| f.twist.to_vec(), set: |f, i, v| f.twist[i] = v },
    FormRow { key: "form-bend", letters: &["X", "Y"], look: Look { low: -340.0, high: 340.0, decimals: 1, ..TURN }, get: |f| f.bend.to_vec(), set: |f, i, v| f.bend[i] = v },
    FormRow { key: "form-taper", letters: &["X", "Y"], look: Look { high: 1000.0, ..PERCENT }, get: |f| f.taper.map(|v| v * 100.0).to_vec(), set: |f, i, v| f.taper[i] = v / 100.0 },
    FormRow { key: "form-squeeze", letters: &[""], look: Look { low: -90.0, high: 300.0, ..PERCENT }, get: |f| vec![f.squeeze * 100.0], set: |f, _, v| f.squeeze = v / 100.0 },
];

/// The numbers before those of a row, as a formula counts them.
fn before_row(row: usize) -> usize {
    FORM_ROWS[..row].iter().map(|r| r.letters.len()).sum()
}

/// The name of a number of Scale and bend.
pub fn form_name(i: usize) -> String {
    (0..FORM_ROWS.len()).rev().find(|r| before_row(*r) <= i).map_or_else(String::new, |r| {
        let letter = FORM_ROWS[r].letters.get(i - before_row(r)).copied().unwrap_or("");
        format!("{} {letter}", tr(FORM_ROWS[r].key)).trim_end().to_owned()
    })
}

/// What is done to a part after its shape is made. It can be changed or
/// taken away at any time.
fn form(app: &mut App, ui: &mut Ui, ids: &[Id]) {
    if !ids.iter().filter_map(|id| app.doc.part(*id)).all(|p| gp_kernel::form::can_be_formed(&p.shape)) {
        ui.add(egui::Label::new(RichText::new(tr("form-exact")).weak().small()).wrap());
        return;
    }
    let forms: Vec<Form> = ids.iter().filter_map(|id| app.doc.part(*id)).map(|p| p.form).collect();
    let mut changed: Option<(usize, usize, f64)> = None;
    let mut book = Book::of(&app.doc, ids, &[]);
    for (n, line) in FORM_ROWS.iter().enumerate() {
        ui.label(RichText::new(tr(line.key)).weak().small()).on_hover_text(tr(&format!("{}-hint", line.key)));
        ui.push_id(line.key, |ui| {
            side_by_side(ui, line.letters.len(), "", |ui, i, width| {
                let all: Vec<f64> = forms.iter().map(|f| (line.get)(f)[i]).collect();
                let tip = format!("{} {}", tr(line.key), line.letters[i]);
                if let Some(v) = linked(ui, &mut book, Field::Form(before_row(n) + i), width, &all, line.look, line.letters[i], tip.trim()) {
                    changed = Some((n, i, v));
                }
            });
        });
    }
    let all: Vec<f64> = forms.iter().map(|f| f.scale[0] * 100.0).collect();
    ui.label(RichText::new(tr("form-scale-all")).weak().small());
    let every = ui.push_id("form-scale-all", |ui| shared(ui, 110.0, &all, PERCENT, "", &tr("form-scale-all"))).inner;
    for p in app.doc.parts.iter_mut().filter(|p| ids.contains(&p.id)) {
        if let Some((n, i, v)) = changed {
            (FORM_ROWS[n].set)(&mut p.form, i, v);
        }
        if let Some(v) = every {
            // Sides that differ keep their proportions.
            let by = v / 100.0 / p.form.scale[0];
            p.form.scale = p.form.scale.map(|s| (s * by).clamp(0.01, 100.0));
        }
    }
    book.write(app, ids, &[]);
    if forms.iter().any(|f| !f.is_plain()) {
        measured_size(app, ui, ids);
        if ids.iter().filter_map(|id| app.doc.part(*id)).any(|p| !p.fits.is_empty() || p.made.is_some()) {
            ui.add(egui::Label::new(RichText::new(tr("form-fits")).weak().small()).wrap());
        }
        if ui.button(format!("{}  {}", icon::ARROW_COUNTER_CLOCKWISE, tr("form-plain"))).clicked() {
            app.doc.parts.iter_mut().filter(|p| ids.contains(&p.id)).for_each(|p| p.form = Form::default());
        }
    }
}

/// Why a part cannot be bent that far, in the language of the window.
pub fn form_refusal(error: &str) -> String {
    let most = error.split("at most ").nth(1).and_then(|t| t.split(' ').next()).filter(|_| error.contains("the bend is"));
    match most {
        Some(n) => trf("err-bend-far", &[&n]),
        None if error.contains("into itself") => tr("err-form-folds"),
        None => error.to_owned(),
    }
}

/// Copies in a row, by typed step, turn and number.
fn copies(app: &mut App, ui: &mut Ui, ids: &[Id]) {
    let linked = |id: &Id| app.doc.part(*id).is_some_and(|p| p.alike.is_some());
    let (some, all) = (ids.iter().any(linked), ids.iter().all(linked));
    if some {
        ui.horizontal_wrapped(|ui| {
            ui.label(closed::copies(app, ids));
            if ui.button(format!("{}  {}", icon::NOT_EQUALS, tr("edit-unlink"))).on_hover_text(tr("edit-unlink-hint")).clicked() {
                app.let_go_of_copies();
            }
        });
    }
    ui.label(RichText::new(tr("props-copies-step")).weak().small());
    vec3(ui, &mut app.copy_offset, PLACE, "mm");
    ui.label(RichText::new(tr("props-copies-turn")).weak().small());
    vec3(ui, &mut app.copy_turn, TURN, "");
    if all {
        // What a copy of a linked part is anyway is no choice.
        ui.add_enabled(false, egui::Checkbox::new(&mut true, tr("props-copies-linked"))).on_disabled_hover_text(tr("linked-anyway"));
    } else {
        ui.checkbox(&mut app.copy_linked, tr("props-copies-linked")).on_hover_text(tr("props-copies-linked-hint"));
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("props-copies-count")).weak());
        ui.add(crate::number::plain(&mut app.copy_count).range(1..=200));
        if ui.button(format!("{}  {}", icon::COPY, tr("props-copies-make"))).on_hover_text(tr("props-copies-hint")).clicked() {
            app.make_copies();
        }
    });
}

/// The material of several parts at once. One part has more to show: see
/// `library::part_section`.
fn material_of_many(app: &mut App, ui: &mut Ui, ids: &[Id]) {
    let chosen: Vec<Option<String>> = ids.iter().filter_map(|id| app.doc.part(*id)).map(|p| p.material.clone()).collect();
    let Some(first) = chosen.first().cloned() else { return };
    let same = chosen.iter().all(|m| *m == first);
    let name = match (&first, same) {
        (_, false) => DASH.to_owned(),
        (Some(id), _) => materials::find(id).map_or_else(|| id.clone(), |m| m.name.clone()),
        (None, _) => tr("material-none"),
    };
    let mut pick: Option<Option<String>> = None;
    egui::ComboBox::from_id_salt("material-many").width(190.0).selected_text(name).show_ui(ui, |ui| {
        if ui.selectable_label(same && first.is_none(), tr("material-none")).clicked() {
            pick = Some(None);
        }
        for m in materials::library() {
            if ui.selectable_label(same && first.as_deref() == Some(m.id.as_str()), &m.name).clicked() {
                pick = Some(Some(m.id.clone()));
            }
        }
    });
    if let Some(choice) = pick {
        for p in app.doc.parts.iter_mut().filter(|p| ids.contains(&p.id)) {
            p.material = choice.clone();
        }
    }
}

/// Facts measured on the built parts: size, volume, weight, triangles.
fn measured(app: &App, ui: &mut Ui, ids: &[Id]) {
    let skin = &app.skin;
    let built: Vec<(&Part, &crate::model::Built)> = ids.iter().filter_map(|id| Some((app.doc.part(*id)?, app.scene.built(*id)?))).collect();
    if built.len() < ids.len() {
        ui.label(RichText::new("…").weak());
        return;
    }
    if let Some(e) = built.iter().find_map(|b| b.1.solid.as_ref().err()) {
        ui.label(RichText::new(format!("{}  {}", icon::WARNING, crate::messages::said(e))).color(skin.danger));
        return;
    }
    let volume: f64 = built.iter().map(|b| b.1.report.volume).sum();
    let triangles: usize = built.iter().map(|b| b.1.report.triangles).sum();
    // As the Print panel reckons: walls of 0.8 mm, 15 % inside, PLA unless a material is chosen.
    let grams: f64 = built
        .iter()
        .filter_map(|(part, b)| {
            let solid = b.solid.as_ref().ok()?;
            let density = part.material.as_deref().and_then(materials::find).map_or(1.24, |m| m.density_g_cm3);
            let shell = (solid.surface_area() * 0.8).min(b.report.volume);
            Some((shell + (b.report.volume - shell) * 0.15) * density / 1000.0)
        })
        .sum();
    let size = match (&built[..], app.scene.bounds(&app.doc, Some(ids))) {
        ([one], _) => one.1.report.size,
        (_, Some((lo, hi))) => (hi - lo).to_array(),
        _ => [0.0; 3],
    };
    egui::Grid::new("props_info").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
        let mut line = |label: &str, value: String, hint: &str| {
            ui.label(RichText::new(tr(label)).weak());
            let shown = ui.label(RichText::new(value).monospace());
            if !hint.is_empty() {
                shown.on_hover_text(tr(hint));
            }
            ui.end_row();
        };
        line("info-size", format!("{} × {} × {}", short(size[0]), short(size[1]), short(size[2])), "");
        line("info-volume", crate::measure!("{} cm³", short(volume / 1000.0)), "");
        line("info-weight", trf("info-about-grams", &[&short(if grams < 10.0 { (grams * 10.0).round() / 10.0 } else { grams.round() })]), "info-weight-hint");
        line("info-triangles", triangles.to_string(), "");
    });
    let open: usize = built.iter().map(|b| b.1.report.open_edges).sum();
    let bad: usize = built.iter().map(|b| b.1.report.non_manifold_edges).sum();
    // One line whatever it says; the terminal has the whole story.
    if let Some(e) = built.iter().find_map(|b| b.1.solid.as_ref().err()) {
        ui.label(RichText::new(format!("{}  {}", icon::WARNING, tr("info-unbuilt"))).color(skin.danger)).on_hover_text(form_refusal(e));
    } else if built.iter().all(|b| b.1.report.is_printable()) {
        ui.label(RichText::new(format!("{}  {}", icon::CHECK_CIRCLE, tr("info-watertight"))).color(skin.success)).on_hover_text(tr("status-watertight-hint"));
    } else {
        ui.label(RichText::new(format!("{}  {}", icon::WARNING, trf("info-not-printable", &[&open, &bad]))).color(skin.danger));
    }
}

/// Solid or hollow, for parts that can be either.
pub(crate) fn hollow_section(app: &mut App, ui: &mut Ui, ids: &[Id]) {
    let shells = ids.iter().filter_map(|id| app.doc.part(*id)).all(|p| p.shape.supports_shell());
    if shells && section(app, ui, "inside", &tr("props-fill"), true, |a| closed::inside(a, ids)) {
        inside(app, ui, ids);
    }
}

pub fn properties(app: &mut App, ui: &mut Ui) {
    // In Edit mode the panel is about the points, edges and faces.
    if app.mode == Mode::Edit {
        crate::edit::panel(app, ui);
        return;
    }
    // A locked part is never changed from here, however it came to be selected.
    let ids: Vec<Id> = app.selection.iter().copied().filter(|id| app.doc.part(*id).is_some_and(|p| !p.locked)).collect();
    if ids.is_empty() {
        ui.label(RichText::new(tr("props-none")).weak());
        return;
    }
    // Always in this order, so that the hand learns where things are.
    ui.spacing_mut().item_spacing.y = 4.0;
    name_and_colour(app, ui, &ids);
    if section(app, ui, "size", &tr("props-size"), true, |a| closed::size(a, &ids)) {
        size(app, ui, &ids);
    }
    hollow_section(app, ui, &ids);
    if let [id] = ids[..] {
        crate::path_fields::slices_section(app, ui, id);
    }
    if section(app, ui, "position", &tr("props-position"), true, |a| closed::position(a, &ids)) {
        position(app, ui, &ids);
    }
    let formed = ids.iter().filter_map(|id| app.doc.part(*id)).any(|p| !p.form.is_plain());
    if section(app, ui, if formed { "form-set" } else { "form" }, &tr("props-form"), formed, |a| closed::form(a, &ids)) {
        form(app, ui, &ids);
    }
    if section(app, ui, "copies", &tr("props-copies"), false, |a| closed::copies(a, &ids)) {
        copies(app, ui, &ids);
    }
    if let [id] = ids[..] {
        // Closed until the part has a joint; each way is remembered apart.
        let jointed = app.doc.joints.iter().any(|j| j.part == id);
        if section(app, ui, if jointed { "joint-set" } else { "joint" }, &tr("props-joint"), jointed, |a| closed::joint(a, id)) {
            joint_editor(app, ui, id);
        }
    }
    if section(app, ui, "material", &tr("props-material-strength"), false, |a| closed::material(a, &ids)) {
        match ids[..] {
            [id] => crate::library::part_section(app, ui, id),
            _ => material_of_many(app, ui, &ids),
        }
    }
    if section(app, ui, "measured", &tr("props-info"), false, |a| closed::measured(a, &ids)) {
        measured(app, ui, &ids);
    }
}

fn joint_editor(app: &mut App, ui: &mut Ui, part: Id) {
    ui.spacing_mut().slider_width = 150.0;
    let own: Vec<Id> = app.doc.joints_of(part).map(|j| j.id).collect();
    for (i, id) in own.iter().enumerate() {
        if own.len() > 1 {
            ui.label(RichText::new(trf("joint-number", &[&(i + 1)])).strong());
        }
        ui.push_id(id, |ui| one_joint(app, ui, *id));
        ui.add_space(8.0);
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button(format!("{}  {}", icon::ARROWS_CLOCKWISE, tr("joint-add-hinge"))).clicked() {
            app.add_joint(JointKind::Hinge);
        }
        if ui.button(format!("{}  {}", icon::ARROWS_HORIZONTAL, tr("joint-add-slider"))).clicked() {
            app.add_joint(JointKind::Slider);
        }
    });
    ui.label(RichText::new(tr(if own.is_empty() { "joint-none" } else { "joint-more" })).weak().small());
}

fn one_joint(app: &mut App, ui: &mut Ui, joint: Id) {
    let Some(index) = app.doc.joints.iter().position(|j| j.id == joint) else { return };
    let mut remove = false;
    let mut drive = None;
    {
        let j = &mut app.doc.joints[index];
        let unit = if j.kind == JointKind::Hinge { "°" } else { " mm" };
        egui::Grid::new("props_joint").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            row(ui, &tr("joint-kind"), |ui| {
                ui.selectable_value(&mut j.kind, JointKind::Hinge, tr("joint-hinge"));
                ui.selectable_value(&mut j.kind, JointKind::Slider, tr("joint-slider"));
            });
            row(ui, &tr("joint-axis"), |ui| {
                for (name, axis) in [("X", [1.0, 0.0, 0.0]), ("Y", [0.0, 1.0, 0.0]), ("Z", [0.0, 0.0, 1.0])] {
                    if ui.selectable_label(j.axis == axis, name).clicked() {
                        j.axis = axis;
                    }
                }
            });
            row(ui, &tr("joint-limits"), |ui| {
                crate::ui::checkbox(ui, &mut j.limited, "");
                ui.add_enabled(j.limited, crate::number::in_unit(&mut j.min, unit).speed(1.0).suffix(crate::i18n::units(unit))).on_disabled_hover_text(tr("why-limits")).accessible_name(tr("joint-from"));
                ui.add_enabled(j.limited, crate::number::in_unit(&mut j.max, unit).speed(1.0).suffix(crate::i18n::units(unit))).on_disabled_hover_text(tr("why-limits")).accessible_name(tr("joint-to"));
            });
        });
        if j.limited {
            crate::ui::checkbox(ui, &mut j.opens, tr("joint-opens")).on_hover_text(tr("joint-opens-hint"));
        }
        ui.label(RichText::new(tr("joint-origin")).weak().small());
        vec3(ui, &mut j.origin, PLACE, "mm");
        let (lo, hi) = if j.limited { (j.min.min(j.max), j.max.max(j.min)) } else if j.kind == JointKind::Hinge { (-180.0, 180.0) } else { (-100.0, 100.0) };
        let mut v = j.value;
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("joint-value")).weak());
            if ui.add(egui::Slider::new(&mut v, lo..=hi).custom_parser(move |t| crate::number::by_unit(t, unit)).suffix(crate::i18n::units(unit)).max_decimals(1)).changed() {
                drive = Some((j.id, v));
            }
        });
        remove |= ui.button(format!("{}  {}", icon::TRASH, tr("joint-remove"))).clicked();
    }
    crate::running::springs(app, ui, joint);
    if let Some((id, v)) = drive {
        app.doc.drive(id, v);
    }
    if remove {
        let id = app.doc.joints[index].id;
        app.doc.joints.remove(index);
        app.doc.tidy_springs();
        app.doc.links.retain(|l| l.driver != id && l.driven != id);
    }
}

fn group_title(skin: &crate::skin::Skin, ui: &mut Ui, key: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(tr(key)).color(skin.muted));
}

/// The switch, and a mark for whether anything overlaps now. Which parts
/// do is said in the terminal, so that nothing here moves while they turn.
fn clash_row(app: &mut App, ui: &mut Ui) {
    ui.horizontal(|ui| {
        crate::ui::checkbox(ui, &mut app.check_clashes, tr("clash-check"));
        if app.check_clashes {
            let count = app.scene.clashes.len();
            let (glyph, ink, text) = if count == 0 { (icon::CHECK_CIRCLE, app.skin.success, tr("clash-none")) } else { (icon::WARNING, app.skin.danger, trf("clash-some", &[&count])) };
            crate::access::tip(ui.label(RichText::new(glyph).color(ink)), text);
        }
    });
}

/// What is played comes first: it must stay under the pointer.
pub fn motion(app: &mut App, ui: &mut Ui) {
    ui.spacing_mut().slider_width = 170.0;
    if app.doc.joints.is_empty() {
        clash_row(app, ui);
        ui.add_space(4.0);
        ui.label(RichText::new(tr("motion-empty")).weak());
        return;
    }
    ui.horizontal(|ui| {
        let (glyph, key) = if app.playing { (icon::PAUSE, "motion-pause") } else { (icon::PLAY, "motion-play") };
        // As wide for one word as for the other: what stands beside it stays.
        let wide = [(icon::PLAY, "motion-play"), (icon::PAUSE, "motion-pause")].map(|(glyph, key)| ui.painter().layout_no_wrap(format!("{glyph}  {}", tr(key)), egui::TextStyle::Button.resolve(ui.style()), app.skin.on_accent).size().x);
        let button = egui::Button::new(RichText::new(format!("{glyph}  {}", tr(key))).color(app.skin.on_accent)).fill(app.skin.accent);
        if ui.add(button.min_size(egui::vec2(wide[0].max(wide[1]) + 2.0 * ui.spacing().button_padding.x, 0.0))).clicked() {
            app.playing = !app.playing;
            if app.play_joint.is_none_or(|id| !app.doc.joints.iter().any(|j| j.id == id)) {
                // Prefer a joint that drives others.
                app.play_joint = app.doc.links.first().map(|l| l.driver).or_else(|| app.doc.joints.first().map(|j| j.id));
            }
        }
        ui.add(crate::number::plain(&mut app.play_speed).speed(1.0).suffix(tr("motion-per-second"))).accessible_name(tr("motion-speed"));
    });
    if !app.doc.springs.is_empty() && crate::ui::step_button(ui, &app.skin, &format!("{}  {}", icon::TIMER, tr("print-run")), false).on_hover_text(tr("print-run-about")).clicked() {
        crate::forms::open(app, crate::running::KEY);
    }
    clash_row(app, ui);
    ui.add_space(4.0);
    let mut drive = None;
    for j in &app.doc.joints {
        let driven = app.doc.links.iter().any(|l| l.driven == j.id);
        let unit = if j.kind == JointKind::Hinge { "°" } else { " mm" };
        let (lo, hi) = if j.limited { (j.min.min(j.max), j.max.max(j.min)) } else if j.kind == JointKind::Hinge { (0.0, 360.0) } else { (-100.0, 100.0) };
        let part = app.doc.part(j.part).map_or(String::new(), |p| p.name.clone());
        // A part may have a hinge and a slider.
        let whose = crate::access::of(&part, &tr(if j.kind == JointKind::Hinge { "joint-hinge" } else { "joint-slider" }));
        ui.horizontal(|ui| {
            if ui.radio(app.play_joint == Some(j.id), "").on_hover_text(tr("motion-drive")).accessible_name(crate::access::of(&whose, &tr("motion-drive"))).clicked() {
                app.play_joint = Some(j.id);
            }
            ui.label(RichText::new(part).weak());
            if driven {
                crate::access::tip(ui.label(RichText::new(icon::LINK).color(app.skin.accent_2)), tr("motion-linked"));
            }
        });
        let mut v = if j.limited { j.value } else { (j.value - lo).rem_euclid(hi - lo) + lo };
        let slider = egui::Slider::new(&mut v, lo..=hi).custom_parser(move |t| crate::number::by_unit(t, unit)).suffix(crate::i18n::units(unit)).max_decimals(1);
        if ui.name_inputs(whose, |ui| ui.add_enabled(!driven, slider)).on_disabled_hover_text(tr("why-driven")).changed() {
            drive = Some((j.id, v));
        }
    }
    if let Some((id, v)) = drive {
        app.doc.drive(id, v);
    }
    links(app, ui);
}

/// The links between joints: which joint follows which, and how.
fn links(app: &mut App, ui: &mut Ui) {
    if app.doc.joints.len() < 2 {
        return;
    }
    ui.add_space(8.0);
    group_title(&app.skin, ui, "motion-links");
    let name = |app: &App, joint: Id| app.doc.joints.iter().find(|j| j.id == joint).and_then(|j| app.doc.part(j.part)).map_or_else(|| format!("#{joint}"), |p| p.name.clone());
    let mut remove = None;
    let mut changed = false;
    for i in 0..app.doc.links.len() {
        let (driver, driven) = (name(app, app.doc.links[i].driver), name(app, app.doc.links[i].driven));
        ui.label(RichText::new(format!("{driver}  {}  {driven}", icon::ARROW_RIGHT)).weak());
        let link = &mut app.doc.links[i];
        let what = |key: &str| crate::access::of(&format!("{driver} {driven}"), &tr(key));
        ui.horizontal_wrapped(|ui| {
            changed |= ui.add(crate::number::plain(&mut link.ratio).speed(0.01).prefix("× ")).on_hover_text(tr("motion-link-ratio")).accessible_name(what("motion-link-ratio-short")).changed();
            changed |= ui.add(crate::number::plain(&mut link.offset).speed(0.5).prefix("+ ")).on_hover_text(tr("motion-link-offset")).accessible_name(what("motion-link-offset-short")).changed();
            changed |= ui.add(crate::number::plain(&mut link.swing).speed(0.1).prefix("~ ")).on_hover_text(tr("motion-link-swing")).accessible_name(what("motion-link-swing-short")).changed();
            changed |= ui.add_enabled(link.swing != 0.0, crate::number::plain(&mut link.cycles).speed(0.1).prefix("n ")).on_hover_text(tr("motion-link-cycles")).on_disabled_hover_text(tr("why-cycles")).accessible_name(what("motion-link-cycles-short")).changed();
            if icon_button(ui, icon::TRASH, ui.visuals().text_color(), &tr("motion-link-remove")).accessible_name(what("motion-link-remove")).clicked() {
                remove = Some(i);
            }
            if !link.curve.is_empty() {
                crate::access::tip(ui.label(icon::WAVE_SINE), tr("motion-link-curve"));
            }
        });
    }
    if let Some(i) = remove {
        app.doc.links.remove(i);
    }
    if changed {
        // Carry the new numbers through from a joint that leads.
        if let Some(lead) = app.doc.links.first().map(|l| l.driver) {
            if let Some(value) = app.doc.joints.iter().find(|j| j.id == lead).map(|j| j.value) {
                app.doc.drive(lead, value);
            }
        }
    }
    let joints: Vec<(Id, String)> = app.doc.joints.iter().map(|j| (j.id, name(app, j.id))).collect();
    let text = |id: Option<Id>| id.and_then(|id| joints.iter().find(|j| j.0 == id)).map_or_else(|| "…".to_string(), |j| j.1.clone());
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        egui::ComboBox::from_id_salt("link-driver").width(80.0).selected_text(text(app.new_link.0)).show_ui(ui, |ui| {
            for (id, label) in &joints {
                ui.selectable_value(&mut app.new_link.0, Some(*id), label);
            }
        }).response.on_hover_text(tr("motion-link-driver"));
        ui.label(icon::ARROW_RIGHT);
        egui::ComboBox::from_id_salt("link-driven").width(80.0).selected_text(text(app.new_link.1)).show_ui(ui, |ui| {
            for (id, label) in &joints {
                ui.selectable_value(&mut app.new_link.1, Some(*id), label);
            }
        }).response.on_hover_text(tr("motion-link-driven"));
        ui.add(crate::number::plain(&mut app.new_link.2).speed(0.01).prefix("× ")).on_hover_text(tr("motion-link-ratio")).accessible_name(tr("motion-link-ratio-short"));
    });
    // A joint follows one other joint, and never, however indirectly, itself.
    let ready = match (app.new_link.0, app.new_link.1) {
        (Some(driver), Some(driven)) => {
            let mut leads = vec![driver];
            let mut at = driver;
            for _ in 0..64 {
                match app.doc.links.iter().find(|l| l.driven == at) {
                    Some(l) => {
                        at = l.driver;
                        leads.push(at);
                    }
                    None => break,
                }
            }
            driver != driven && !leads.contains(&driven) && !app.doc.links.iter().any(|l| l.driven == driven) && joints.iter().any(|j| j.0 == driver) && joints.iter().any(|j| j.0 == driven)
        }
        _ => false,
    };
    if ui.add_enabled(ready, egui::Button::new(format!("{}  {}", icon::LINK, tr("motion-link-add")))).on_disabled_hover_text(tr("motion-link-hint")).clicked() {
        if let (Some(driver), Some(driven)) = (app.new_link.0, app.new_link.1) {
            app.doc.links.push(gp_kernel::scene::Link::plain(driver, driven, app.new_link.2));
            if let Some(value) = app.doc.joints.iter().find(|j| j.id == driver).map(|j| j.value) {
                app.doc.drive(driver, value);
            }
            app.new_link = (None, None, 1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::tests::app;
    use serde_json::json;

    /// Boxes of different widths, none selected.
    fn boxes(app: &mut App, count: usize) -> Vec<Id> {
        for i in 0..count {
            app.run_command("add_box", json!({"width": 10 + i, "depth": 10, "height": 10, "position": [i * 20, 0, 0]})).unwrap();
        }
        app.selection.clear();
        app.doc.parts.iter().map(|p| p.id).collect()
    }

    #[test]
    fn groups_fold_and_the_search_looks_into_them() {
        let (mut app, _) = app("list");
        let ids = boxes(&mut app, 4);
        let group = app.doc.group_parts(&ids[1..3], "Pair").unwrap();
        app.doc.part_mut(ids[2]).unwrap().name = "Axle".into();
        let rows = |folded: bool, find: &str| listed(&app.doc, |_| folded, find);
        // The group stands where its first part stood, its parts under it.
        assert_eq!(rows(false, ""), vec![(Row::Part(ids[0]), false), (Row::Group(group), false), (Row::Part(ids[1]), true), (Row::Part(ids[2]), true), (Row::Part(ids[3]), false)]);
        assert_eq!(rows(true, ""), vec![(Row::Part(ids[0]), false), (Row::Group(group), false), (Row::Part(ids[3]), false)]);
        // A part is found by its name even in a folded group, and a group by its own.
        assert_eq!(rows(true, "axl"), vec![(Row::Group(group), false), (Row::Part(ids[2]), true)]);
        assert_eq!(rows(true, " PAIR ").len(), 3);
        assert!(rows(false, "no such").is_empty());
    }

    #[test]
    fn a_number_typed_for_several_parts_sets_them_all_in_one_step() {
        let (mut app, ctx) = app("many");
        let ids = boxes(&mut app, 3);
        app.end_frame(&ctx);
        assert_eq!(shared_nums(&app.doc, &ids), vec![Num::Width, Num::Depth, Num::Height]);
        // Widths differ, so the field shows a dash; depths agree.
        assert_eq!(values(&app.doc, &ids, Num::Width), vec![10.0, 11.0, 12.0]);
        assert_eq!(values(&app.doc, &ids, Num::Depth), vec![10.0; 3]);
        set_num(&mut app.doc, &ids, Num::Width, 25.0);
        app.end_frame(&ctx);
        assert_eq!(values(&app.doc, &ids, Num::Width), vec![25.0; 3]);
        app.undo();
        assert_eq!(values(&app.doc, &ids, Num::Width), vec![10.0, 11.0, 12.0], "one step takes it back for all");
        // Only what every part has is offered.
        app.run_command("add_cylinder", json!({"diameter": 8, "height": 30})).unwrap();
        let all: Vec<Id> = app.doc.parts.iter().map(|p| p.id).collect();
        assert_eq!(shared_nums(&app.doc, &all), vec![Num::Height]);
        assert_eq!(trimmed(70.0, 3), "70");
        assert_eq!(trimmed(2.50, 3), "2.5");
        assert_eq!(trimmed(-0.0001, 2), "0");
        assert_eq!(trimmed(1200.0, 0), "1200");
    }

    #[test]
    fn scale_and_bend_can_be_set_shown_and_taken_away() {
        let (mut app, ctx) = app("form");
        let ids = boxes(&mut app, 2);
        app.selection = ids.clone();
        for line in &FORM_ROWS {
            for i in 0..line.letters.len() {
                let mut form = Form::default();
                let v = (line.get)(&form)[i] + 5.0;
                (line.set)(&mut form, i, v);
                assert!(((line.get)(&form)[i] - v).abs() < 1e-9 && !form.is_plain(), "{}", line.key);
            }
        }
        app.doc.parts[0].form.bend = [300.0, 0.0];
        app.build_parts();
        app.settings.panels.sections.insert("form-set".into(), true);
        frame(&mut app, &ctx, [900.0, 900.0]);
        let error = app.scene.built(ids[0]).unwrap().solid.as_ref().err().unwrap();
        assert!(!form_refusal(error).contains('`') && form_refusal(error) != *error, "{error}");
        // A part that bends is copied with its bend.
        app.doc.parts[0].form.bend = [20.0, 0.0];
        app.selection = vec![ids[0]];
        app.copy_selection();
        app.paste();
        assert_eq!(app.doc.parts.last().unwrap().form.bend, [20.0, 0.0]);
    }

    #[test]
    fn every_number_of_a_shape_can_be_read_and_set() {
        let (mut app, _) = app("nums");
        app.run_command("add_box", json!({"width": 10, "depth": 20, "height": 30})).unwrap();
        app.run_command("add_cylinder", json!({"diameter": 8, "height": 30})).unwrap();
        app.run_command("add_sphere", json!({"diameter": 12})).unwrap();
        app.run_command("add_sphere", json!({"size": [10, 20, 30]})).unwrap();
        let mut seen = 0;
        for part in &mut app.doc.parts {
            for num in NUMS {
                let Some(old) = num.of(&part.shape) else { continue };
                num.set(&mut part.shape, old + 4.0);
                assert_eq!(num.of(&part.shape), Some(old + 4.0), "{num:?} of {}", part.shape.kind());
                seen += 1;
            }
        }
        assert!(seen >= 10);
        assert!(has_box_sizes(&app.doc.parts[0].shape) && !has_box_sizes(&app.doc.parts[1].shape));
    }

    #[test]
    fn groups_come_through_undo_copies_tabs_and_files() {
        let (mut app, ctx) = app("groups");
        let ids = boxes(&mut app, 3);
        app.end_frame(&ctx);
        app.selection = ids[..2].to_vec();
        assert!(crate::command::why_not(&app, "modify-ungroup").is_some());
        group_selection(&mut app);
        app.end_frame(&ctx);
        let group = app.doc.groups[0].id;
        assert_eq!(app.doc.members(group), ids[..2].to_vec());
        assert!(crate::command::why_not(&app, "modify-ungroup").is_none());
        // Ungrouping is a step, and undoing it gives the group back.
        ungroup_selection(&mut app);
        app.end_frame(&ctx);
        assert!(app.doc.groups.is_empty() && app.doc.parts.len() == 3);
        app.undo();
        assert_eq!(app.doc.members(group), ids[..2].to_vec());
        // The whole group copied and pasted is a group again; one part of it is not.
        app.copy_selection();
        app.paste();
        assert_eq!(app.doc.groups.len(), 2);
        assert_eq!(app.doc.groups[1].name, app.doc.groups[0].name);
        assert_eq!(app.doc.members(app.doc.groups[1].id), app.selection);
        app.selection = vec![ids[0]];
        app.copy_selection();
        app.paste();
        assert!(app.doc.part(app.selection[0]).unwrap().group.is_none());
        // A copy of one part stays in the group; a copy of all of it is a new group.
        app.selection = vec![ids[0]];
        app.duplicate_selection();
        assert_eq!(app.doc.part(app.selection[0]).unwrap().group, Some(group));
        app.selection = app.doc.members(group);
        app.duplicate_selection();
        assert_eq!(app.doc.groups.len(), 3);
        // Deleting the last part of a group takes the group away.
        app.selection = app.doc.members(app.doc.groups[2].id);
        app.delete_selection();
        app.end_frame(&ctx);
        assert_eq!(app.doc.groups.len(), 2);
        // Another tab has its own groups, and coming back finds these.
        let here = app.doc.groups.clone();
        app.new_tab(Document::default(), None);
        assert!(app.doc.groups.is_empty());
        app.switch_tab(0);
        assert_eq!(app.doc.groups, here);
        // A saved project has them; a project without groups is written as before.
        let text = app.doc.to_json().unwrap();
        assert_eq!(Document::from_json(&text).unwrap().groups, here);
        let ids: Vec<Id> = app.doc.parts.iter().map(|p| p.id).collect();
        app.doc.ungroup_parts(&ids);
        assert!(!app.doc.to_json().unwrap().contains("group"));
    }

    #[test]
    fn what_is_added_together_is_one_group_and_renamed_as_one() {
        let (mut app, _) = app("sets");
        crate::forms::open(&mut app, "add-planetary");
        crate::forms::apply(&mut app);
        assert!(app.doc.parts.len() > 2);
        assert_eq!(app.doc.groups.len(), 1, "a set of gears is listed as one thing");
        let group = app.doc.groups[0].id;
        assert_eq!(app.doc.members(group).len(), app.doc.parts.len());
        assert_eq!(app.doc.groups[0].name, "Planetary gears");
        assert_eq!(shared_words(&["Pi 4B board", "Pi 4B case base", "Pi 4B case lid"]), "Pi 4B");
        assert_eq!(shared_words(&["Sun gear", "Ring gear"]), "");
        // One box is no group.
        boxes(&mut app, 1);
        assert_eq!(app.doc.groups.len(), 1);
        // With all of the group selected, renaming is for the group.
        app.selection = app.doc.members(group);
        start_rename(&mut app);
        assert!(app.panels.rename.as_ref().is_some_and(|r| r.row == Row::Group(group)));
        act_rename(&mut app, Row::Group(group), "  Drive  ");
        assert_eq!(app.doc.groups[0].name, "Drive");
        // The group's switches reach every part of it.
        let ids = app.doc.members(group);
        app.set_flag(Flag::Locked, Some(&ids), true);
        assert!(ids.iter().all(|id| app.doc.part(*id).unwrap().locked));
        // With one part selected, renaming is for that part, and an empty name changes nothing.
        let last = app.doc.parts.last().unwrap().id;
        app.selection = vec![last];
        start_rename(&mut app);
        assert!(app.panels.rename.as_ref().is_some_and(|r| r.row == Row::Part(last)));
        let old = app.doc.part(last).unwrap().name.clone();
        act_rename(&mut app, Row::Part(last), "   ");
        assert_eq!(app.doc.part(last).unwrap().name, old);
    }

    #[test]
    fn motion_comes_with_the_first_joint_or_when_asked_for() {
        let (mut app, _) = app("motion");
        let ids = boxes(&mut app, 1);
        assert!(!motion_wanted(&app), "nothing moves yet");
        app.selection = ids.clone();
        app.add_joint(JointKind::Hinge);
        assert!(motion_wanted(&app));
        app.doc.joints.clear();
        assert!(!motion_wanted(&app));
        // Shown by hand from the Window menu, it stays.
        asked_for(&mut app, Module::Parts);
        assert!(!motion_wanted(&app));
        asked_for(&mut app, Module::Motion);
        assert!(motion_wanted(&app));
        app.settings.panels.motion_always = false;
        // A Motion window that floats was put there by the user.
        app.settings.dock.put(Module::Motion, Place::Float);
        assert!(motion_wanted(&app));
    }

    #[test]
    fn settings_from_before_this_panel_still_load() {
        let mut saved = serde_json::to_value(crate::app::Settings::default()).unwrap();
        saved.as_object_mut().unwrap().remove("panels");
        let read: crate::app::Settings = serde_json::from_value(saved).unwrap();
        assert_eq!(read.panels, Saved::default());
        // What was opened and closed is written down and read back.
        let mut settings = crate::app::Settings::default();
        settings.panels.sections.insert("copies".into(), true);
        settings.panels.motion_always = true;
        let text = serde_json::to_string(&settings).unwrap();
        assert_eq!(serde_json::from_str::<crate::app::Settings>(&text).unwrap().panels, settings.panels);
    }

    /// One frame of the window without its views, of the given size.
    fn frame(app: &mut App, ctx: &egui::Context, size: [f32; 2]) {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size.into())), ..Default::default() };
        let skin = app.skin.clone();
        ctx.run_ui(input, |ui| {
            let bar = |v: i8| egui::Frame::new().fill(skin.panel).inner_margin(egui::Margin::symmetric(10, v));
            egui::Panel::top("menu").frame(bar(4)).show_separator_line(false).show(ui, |ui| crate::menus::bar(app, ui));
            crate::dock::bars(app, ui, Place::Top);
            egui::Panel::top("tabs").frame(bar(3)).exact_size(34.0).show_separator_line(false).show(ui, |ui| crate::ui::tab_strip(app, ui));
            egui::Panel::bottom("status").frame(bar(0)).exact_size(28.0).show(ui, |ui| crate::ui::status_bar(app, ui));
            crate::dock::bars(app, ui, Place::Left);
            crate::dock::cards(app, ui, Place::Right);
        })
        .textures_delta
        .clear();
    }

    #[test]
    fn the_size_of_a_part_is_in_sight_in_a_small_window() {
        let (mut app, ctx) = app("small");
        app.skin.apply(&ctx, false);
        app.load(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/demo.gpb")));
        assert_eq!(app.doc.parts.len(), 7);
        app.selection = vec![app.doc.parts[0].id];
        for size in [[960.0, 600.0], [1440.0, 900.0]] {
            app.panels.size_row = None;
            for _ in 0..4 {
                frame(&mut app, &ctx, size);
            }
            let (row, sight) = app.panels.size_row.expect("the size row is drawn");
            assert!(row.height() > 10.0 && row.width() > 150.0, "three numbers in one row: {row:?}");
            assert!(sight.contains_rect(row), "at {size:?} the size is at {row:?}, in sight is {sight:?}");
            assert!(row.bottom() < size[1] - 28.0, "above the status bar");
        }
        // Several parts: the row is still there for what they share.
        app.selection = vec![app.doc.parts[5].id, app.doc.parts[6].id];
        app.panels.size_row = None;
        for _ in 0..3 {
            frame(&mut app, &ctx, [960.0, 600.0]);
        }
        // In Edit mode the panel is about the shape, with the way back on top.
        app.selection = vec![app.doc.parts[0].id];
        app.toggle_mode();
        app.panels.size_row = None;
        for _ in 0..3 {
            frame(&mut app, &ctx, [960.0, 600.0]);
        }
        assert!(app.panels.size_row.is_none(), "the part's own numbers give way to the edit controls");
    }

    #[test]
    fn the_panels_are_drawn_narrow_wide_and_in_both_languages() {
        let (mut app, ctx) = app("drawn");
        app.load(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/demo.gpb")));
        let all: Vec<Id> = app.doc.parts.iter().map(|p| p.id).collect();
        app.doc.group_parts(&all[2..4], "Gears");
        for key in ["size", "inside", "position", "copies", "joint", "joint-set", "material", "measured", "size-more", "inside-more"] {
            app.settings.panels.sections.insert(key.into(), true);
        }
        for language in ["en", "ru"] {
            app.set_language(language);
            for width in [150.0, 340.0] {
                for chosen in [vec![], vec![all[0]], vec![all[2]], all.clone()] {
                    app.selection = chosen;
                    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 2000.0))), ..Default::default() };
                    ctx.run_ui(input, |ui| {
                        parts(&mut app, ui);
                        properties(&mut app, ui);
                        motion(&mut app, ui);
                    })
                    .textures_delta
                    .clear();
                }
            }
        }
        assert_eq!(app.doc.parts.len(), 7, "drawing changes nothing");
    }
}
