//! The window around the views: menus, the tool options bar, the toolbar,
//! the status bar, dialogs and messages.

use eframe::egui::{self, Align, Key, KeyboardShortcut, Layout, Modifiers, RichText, Ui, Vec2};
use egui_phosphor::regular as icon;
use gp_kernel::mesh::BoolOp;
use gp_kernel::profile::Profile;

use crate::app::{App, Draft, Mode, Pending, ToastKind, Tool, tool_info};
use crate::command::why_not;
use crate::fonts::strong;
use crate::i18n::{tr, trf};
use crate::skin::{Depth, faded};

const CMD: Modifiers = Modifiers::COMMAND;
const CMD_SHIFT: Modifiers = Modifiers { shift: true, ..Modifiers::COMMAND };

/// A number in millimetres that can be dragged or typed exactly.
pub fn mm(ui: &mut Ui, value: &mut f64) -> egui::Response {
    ui.add(crate::number::mm(value).speed(0.1).range(0.0..=100_000.0).max_decimals(3).suffix(crate::i18n::units(" mm")))
}

pub fn labelled_mm(ui: &mut Ui, label: &str, value: &mut f64) -> egui::Response {
    ui.label(RichText::new(label).weak());
    mm(ui, value)
}

fn shortcut_text(ui: &Ui, mods: Modifiers, key: Key) -> String {
    crate::command::key_text(ui.ctx(), mods, key)
}

/// A legal line, the same in every language.
const COPYRIGHT: &str = "© 2026 Geekatplay Studio";

/// Keys pressed in a window beside the main one go to the main one, which
/// knows what they mean now. Letters that are typed there stay there.
pub fn pass_keys(app: &mut App, ctx: &egui::Context) {
    use egui::Event::{Copy, Cut, Key as Pressed, Paste};
    let typing = ctx.egui_wants_keyboard_input() || egui::Popup::is_any_open(ctx);
    let keys: Vec<egui::Event> = ctx.input(|i| i.events.iter().filter(|e| matches!(e, Copy | Cut | Paste(_) | Pressed { pressed: true, .. })).cloned().collect());
    if !keys.is_empty() {
        app.passed.0.extend(keys);
        app.passed.1 |= typing;
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }
}

/// Something in the main window waits for the user.
fn asks(app: &App) -> bool {
    app.coffee.card || app.confirm_discard.is_some() || app.command.open || app.command.form.is_some() || app.library.open || app.settings_form.open || app.show_about || app.show_shortcuts || app.licence.open || app.export_form.is_some() || app.outline.of.is_some()
}

/// Keyboard shortcuts. Ignored while a text field has the keyboard.
pub fn shortcuts(app: &mut App, ui: &mut Ui) {
    let (keys, typing) = std::mem::take(&mut app.passed);
    let asked = asks(app);
    let passed = !keys.is_empty();
    if passed {
        // The field that had the keyboard here is not meant by them.
        ui.ctx().memory_mut(|m| m.focused().map(|id| m.surrender_focus(id)));
        ui.ctx().input_mut(|i| i.events.extend(keys));
    }
    press_shortcuts(app, ui, typing);
    if passed && !asked && asks(app) {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
    }
}

fn press_shortcuts(app: &mut App, ui: &mut Ui, typing: bool) {
    let ctx = ui.ctx().clone();
    wall_of_its_own(app, &ctx);
    let hit = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)));
    // The question about unsaved work has the keyboard to itself.
    if app.confirm_discard.is_some() {
        if hit(Modifiers::NONE, Key::Escape) {
            app.confirm_discard = None;
        }
        return;
    }
    if crate::settings::take_key(app, &ctx) {
        return;
    }
    let edits_text = typing || ctx.egui_wants_keyboard_input() || app.command.open || app.command.form.is_some();
    if hit(CMD, Key::T) {
        app.guarded(Pending::New, &ctx);
    }
    let count = app.tabs.len();
    if hit(Modifiers { shift: true, ..Modifiers::CTRL }, Key::Tab) {
        app.switch_tab((app.active_tab + count - 1) % count);
    }
    if hit(Modifiers::CTRL, Key::Tab) {
        app.switch_tab((app.active_tab + 1) % count);
    }
    // These also work while something is being typed.
    const ALWAYS: [&str; 17] = [
        "step-build", "step-test", "step-materials", "print-strength",
        "file-save-as", "file-save", "file-new", "file-open", "file-quit", "file-close-tab", "file-send-meshwright", "file-export-again", "file-export", "file-print", "help-commands", "settings-title", "help-manual",
    ];
    // Copy, cut and paste come below, Delete has more than one meaning.
    const APART: [&str; 4] = ["edit-copy", "edit-cut", "edit-paste", "edit-delete"];
    let mut delete = false;
    // F6 leaves a field as well: a function key types nothing.
    const AREAS: [&str; 2] = ["view-area-next", "view-area-previous"];
    let function_key = |key: Key| key.name().strip_prefix('F').is_some_and(|n| n.parse::<u8>().is_ok());
    // Behind an open window or menu, plain keys leave the parts alone.
    let covered = app.coffee.card || app.show_shortcuts || app.show_about || app.updates.open() || app.licence.open || app.settings_form.open || app.library.open || app.export_form.is_some() || app.outline.of.is_some() || egui::Popup::is_any_open(&ctx);
    // Before the commands: Ctrl+Z would take Ctrl+Shift+Z as its own, the
    // Shift being one key more than it asks for.
    if !edits_text && hit(CMD_SHIFT, Key::Z) {
        app.redo();
    }
    for (name, mods, key) in crate::command::keys(app) {
        if covered && !mods.command && !mods.alt && !function_key(key) {
            continue;
        }
        let always = ALWAYS.contains(&name) && (mods.command || mods.alt) || AREAS.contains(&name) && function_key(key);
        if edits_text && !always || APART[..3].contains(&name) {
            continue;
        }
        // In Edit mode the numbers choose points, edges and faces.
        if app.mode == Mode::Edit && crate::path_edit::editing(app).is_none() && name.starts_with("look-") && mods.is_none() {
            continue;
        }
        if !hit(mods, key) {
            continue;
        }
        match name {
            "edit-delete" => delete = true,
            _ => crate::command::run(app, &ctx, name),
        }
    }
    // The fifth step has the key that printing has everywhere; this one is for who counts.
    if hit(CMD, crate::flow::FIFTH) {
        crate::flow::go(app, crate::flow::Step::Print);
    }
    // The search and the command form have the keyboard to themselves.
    if edits_text {
        return;
    }
    // With Ctrl the arrows move by a tenth of the step.
    for name in ["edit-nudge-left", "edit-nudge-right", "edit-nudge-up", "edit-nudge-down"] {
        if crate::command::key_of(app, name).is_some_and(|(m, k)| !m.command && hit(m | CMD, k)) {
            crate::command::run(app, &ctx, name);
        }
    }
    let plain = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
    // Copy, cut and paste arrive as events of their own on some systems
    // and as keys on others: take either, once.
    let (mut copy, mut cut, mut paste) = ctx.input(|i| {
        let has = |f: fn(&egui::Event) -> bool| i.events.iter().any(f);
        (has(|e| matches!(e, egui::Event::Copy)), has(|e| matches!(e, egui::Event::Cut)), has(|e| matches!(e, egui::Event::Paste(_))))
    });
    let other = |name: &str| crate::command::key_of(app, name).is_some_and(|(m, k)| hit(m, k));
    copy |= other("edit-copy");
    cut |= other("edit-cut");
    paste |= other("edit-paste");
    if copy {
        app.copy_selection();
    }
    if cut {
        app.cut_selection();
    }
    if paste && app.draft == Draft::None {
        app.paste();
    }
    // Under an open window the parts are not what the key is meant for.
    if !covered && (delete || plain(Key::Backspace)) {
        match &mut app.draft {
            Draft::Points { pts, .. } if !pts.is_empty() => {
                pts.pop();
            }
            Draft::None => app.delete_selection(),
            _ => {}
        }
    }
    // Tab in a view; on a control it goes to the next one.
    if std::mem::take(&mut app.access.tab) {
        app.toggle_mode();
    }
    if app.mode == Mode::Edit {
        crate::edit::keys(app, ui);
    }
    // Esc that left a control or closed a list has done its step.
    if !app.access.esc_used && plain(Key::Escape) {
        // The topmost thing closes, one at a time.
        if crate::coffee::escape(app) {
        } else if app.pie.is_some() || app.flyout.is_some() {
            app.pie = None;
            app.flyout = None;
        } else if app.export_form.is_some() {
            app.export_form = None;
        } else if app.outline.of.is_some() {
            crate::outline::close(app);
        } else if app.show_steps {
            app.show_steps = false;
        } else if app.variables.open {
            app.variables.open = false;
        } else if app.licence.open {
            app.licence.open = false;
        } else if app.show_about || app.show_shortcuts {
            (app.show_about, app.show_shortcuts) = (false, false);
        } else if app.settings_form.open {
            app.settings_form.open = false;
        } else if app.library.open {
            crate::library::close(app);
        } else if app.form.as_ref().is_some_and(|f| f.pick.is_some()) {
            // Only the waiting for a click ends.
            app.form.as_mut().map(|f| f.pick = None);
        } else if app.draft != Draft::None {
            app.draft = Draft::None;
        } else if app.mode == Mode::Edit && !crate::edit::escape(app) {
            app.toggle_mode();
        } else if app.tool != Tool::Select {
            app.set_tool(Tool::Select);
        } else if app.form.is_some() {
            crate::forms::close(app);
        } else if crate::filaments::escape(app) {
        } else {
            // A copy that is being dragged goes back first.
            app.drag = None;
            app.handle_drag = None;
            app.settle_copy(false);
            app.selection.clear();
            app.marks.clear();
        }
    }
    // Enter with a tool that draws and nothing begun: a shape of the usual
    // size in the middle of the view, with its sizes open for typing.
    if app.draft == Draft::None && app.form.is_none() && !covered && ctx.input(|i| i.key_pressed(Key::Enter) && i.modifiers.is_none()) && crate::access::draw_here(app) {
        plain(Key::Enter);
    }
    if !covered && plain(Key::Enter) {
        match app.draft {
            Draft::Pull { .. } => app.commit_draft(),
            Draft::Points { .. } => {
                let (index, at) = (app.active_view, ctx.pointer_hover_pos().unwrap_or_default());
                let cam = app.views[index];
                crate::pen::finish(app, at, &cam, app.view_rects[index], false);
            }
            Draft::None if app.form.is_some() => crate::forms::apply(app),
            _ => {}
        }
    }
}

/// The Wall tool keeps its thickness where hollow shapes keep their wall.
/// The two change places when the tool is taken up and when it is put
/// down, so that a wall drawn does not make the next box hollow.
fn wall_of_its_own(app: &mut App, ctx: &egui::Context) {
    let id = egui::Id::unique("wall-tool-thickness");
    let (other, inside) = ctx.data(|d| d.get_temp::<(f64, bool)>(id)).unwrap_or((0.0, false));
    if (app.tool == Tool::Wall) != inside {
        let wall = std::mem::replace(&mut app.settings.params.wall, other);
        ctx.data_mut(|d| d.insert_temp(id, (wall, !inside)));
    }
}

/// Tools that share one toolbar button. The button shows the one used
/// last; clicking it again, or right-clicking, opens the rest.
struct Family {
    id: &'static str,
    /// The word under the button.
    name: &'static str,
    tools: &'static [Tool],
}

const FAMILIES: &[Family] = &[
    Family { id: "select", name: "tools-select", tools: &[Tool::Select, Tool::Lasso] },
    Family { id: "draw", name: "tools-draw", tools: &[Tool::Pen, Tool::Wall, Tool::Rect, Tool::Circle, Tool::Polygon] },
    Family { id: "solid", name: "tools-solid", tools: &[Tool::Box, Tool::Cylinder, Tool::Sphere, Tool::Ellipsoid, Tool::Cone, Tool::Pyramid, Tool::Prism] },
    Family { id: "text", name: "tools-text", tools: &[Tool::Text] },
];
const MEASURE: Family = Family { id: "measure", name: "tools-measure", tools: &[Tool::Measure] };

/// A list that opens beside a toolbar button. Returns true when a press
/// landed outside both the list and its button, which should close it.
fn flyout(ui: &Ui, skin: &crate::skin::Skin, id: &str, button: egui::Rect, add: impl FnOnce(&mut Ui)) -> bool {
    let area = egui::Area::new(egui::Id::unique(("flyout", id)))
        .order(egui::Order::Foreground)
        // Beside a bar that runs down a side, under one that runs across.
        .fixed_pos(if ui.layout().is_horizontal() { button.left_bottom() + Vec2::new(-4.0, 8.0) } else { button.right_top() + Vec2::new(10.0, -4.0) })
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(skin.elevated)
                .stroke(skin.outline())
                .corner_radius(skin.panel_radius)
                .inner_margin(egui::Margin::same(6))
                .shadow(skin.cast(Depth::Float))
                .show(ui, |ui| {
                    // Opened by key, the keys go to its first row; Tab and
                    // the arrows stay in it until it closes.
                    crate::access::kept(ui, "flyout", |ui| {
                        ui.set_width(208.0);
                        ui.spacing_mut().item_spacing.y = 2.0;
                        add(ui);
                    });
                });
        });
    ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !area.response.rect.contains(p) && !button.contains(p)))
        || ui.input(|i| i.key_pressed(Key::Escape))
}

/// One row of a flyout: icon, name and shortcut.
fn flyout_row(ui: &mut Ui, skin: &crate::skin::Skin, glyph: &str, label: &str, shortcut: &str, active: bool, why: Option<String>) -> bool {
    let enabled = why.is_none();
    // A row that cannot be used is still a stop, so that its reason is heard.
    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), if enabled { egui::Sense::click() } else { egui::Sense::focusable_noninteractive() });
    response.widget_info(|| {
        let name = match (&why, shortcut.is_empty()) {
            (Some(why), _) => format!("{label}. {why}"),
            (None, false) => format!("{label}, {shortcut}"),
            (None, true) => label.to_owned(),
        };
        egui::WidgetInfo::selected(egui::Role::MenuItem, enabled, active, name)
    });
    let painter = ui.painter();
    if active {
        painter.rect_filled(rect, skin.radius, skin.tint());
    } else if (response.hovered() || response.has_focus()) && enabled {
        painter.rect_filled(rect, skin.radius, skin.hover);
    }
    let ink = if !enabled {
        crate::skin::faded(skin.muted, 0.5)
    } else if active {
        skin.accent_2
    } else {
        skin.text
    };
    painter.text(rect.left_center() + Vec2::new(16.0, 0.0), egui::Align2::CENTER_CENTER, glyph, skin.font(17.0), ink);
    painter.text(rect.left_center() + Vec2::new(34.0, 0.0), egui::Align2::LEFT_CENTER, label, skin.font(13.5), ink);
    painter.text(rect.right_center() - Vec2::new(8.0, 0.0), egui::Align2::RIGHT_CENTER, shortcut, skin.font(12.0), skin.muted);
    let response = if let Some(why) = why { response.on_hover_text(why) } else { response };
    response.clicked()
}

/// The small corner mark that says a button has more behind it.
fn more_mark(ui: &Ui, skin: &crate::skin::Skin, rect: egui::Rect) {
    // Beside the icon, clear of the name under it.
    let c = rect.center() + Vec2::new(18.0, 2.0);
    ui.painter().add(egui::Shape::convex_polygon(vec![c, c - Vec2::new(5.0, 0.0), c - Vec2::new(0.0, 5.0)], skin.muted, egui::Stroke::NONE));
}

/// One button for a family of tools, with the list of the rest.
fn family_button(app: &mut App, ui: &mut Ui, family: &'static Family) {
    let skin = app.skin.clone();
    let active = family.tools.contains(&app.tool);
    if active {
        app.family_last.insert(family.id, app.tool);
    }
    let shown = app.family_last.get(family.id).copied().unwrap_or(family.tools[0]);
    let info = tool_info(shown);
    let many = family.tools.len() > 1;
    let tip = match info.shortcut {
        Some(k) => format!("{}  ({})", tr(info.key), k.name()),
        None => tr(info.key),
    };
    let response = crate::start::seen(tool_button(app, ui, info.icon, &tr(family.name), active), family.id);
    let open = app.flyout == Some(family.id);
    if many {
        more_mark(ui, &skin, response.rect);
        ui.ctx().accesskit_node_builder(response.id, |node| node.set_expanded(open));
    }
    let response = if open { response } else { response.on_hover_text(tip) };
    if response.clicked() {
        if active && many {
            app.flyout = if open { None } else { Some(family.id) };
        } else {
            app.set_tool(shown);
            app.flyout = None;
        }
    }
    if response.secondary_clicked() && many {
        app.flyout = Some(family.id);
    }
    if app.flyout == Some(family.id) {
        let mut pick = None;
        let close = flyout(ui, &skin, family.id, response.rect, |ui| {
            for t in family.tools {
                let i = tool_info(*t);
                let key = i.shortcut.map(|k| k.name().to_owned()).unwrap_or_default();
                if flyout_row(ui, &skin, i.icon, &tr(i.key), &key, app.tool == *t, None) {
                    pick = Some(*t);
                }
            }
        });
        if let Some(t) = pick {
            app.set_tool(t);
            app.flyout = None;
        } else if close {
            app.flyout = None;
        }
    }
}

/// The toolbar: seven named tools and no more. A new one goes into a
/// family, into the Library, or takes the place of one of these.
pub fn toolbar(app: &mut App, ui: &mut Ui) {
    app.access.tight_tools = false;
    if ui.layout().is_horizontal() {
        return tools(app, ui);
    }
    // Down a side of a small window, or at a large size, the names under
    // the icons go first; if that is not enough the column scrolls.
    let room = ui.available_height();
    let buttons = (FAMILIES.len() + 3) as f32;
    let needs = |button: Vec2| buttons * (button.y + 1.0) + 2.0 * 14.0 + 4.0;
    app.access.tight_tools = app.settings.tool_names && room < needs(TOOL_BUTTON);
    tools(app, ui);
}

fn tools(app: &mut App, ui: &mut Ui) {
    // The same buttons run down a side, along the top or bottom, or wrap
    // in a window, by the layout they are put in.
    ui.spacing_mut().item_spacing = if ui.layout().is_horizontal() { Vec2::new(2.0, 1.0) } else { Vec2::new(0.0, 1.0) };
    ui.add_space(2.0);
    let skin = app.skin.clone();
    for (n, family) in FAMILIES.iter().enumerate() {
        if n == 1 {
            ui.add_space(3.0);
            ui.separator();
            ui.add_space(3.0);
        }
        family_button(app, ui, family);
    }
    ui.add_space(3.0);
    ui.separator();
    ui.add_space(3.0);

    let response = tool_button(app, ui, icon::BOOKS, &tr("tools-library"), app.library.open);
    if response.on_hover_text(tr("library-hint")).clicked() {
        crate::library::toggle(app);
    }

    // Combining parts: the first part selected is kept and changed, the
    // others are what it is joined with or cut by.
    let response = tool_button(app, ui, icon::UNITE, &tr("tools-combine"), app.flyout == Some("combine"));
    more_mark(ui, &skin, response.rect);
    let open = app.flyout == Some("combine");
    ui.ctx().accesskit_node_builder(response.id, |node| node.set_expanded(open));
    let response = if open { response } else { response.on_hover_text(tr("family-combine")) };
    if response.clicked() || response.secondary_clicked() {
        app.flyout = if open { None } else { Some("combine") };
    }
    if app.flyout == Some("combine") {
        let mut act: Option<Option<BoolOp>> = None;
        // The keys as they are set now, not as they were at first.
        let ctx = ui.ctx().clone();
        let key = |name: &str| crate::command::key_of(app, name).map_or_else(String::new, |(m, k)| crate::command::key_text(&ctx, m, k));
        let close = flyout(ui, &skin, "combine", response.rect, |ui| {
            if flyout_row(ui, &skin, icon::UNITE, &tr("bool-union"), &key("bool-union"), false, why_not(app, "bool-union")) {
                act = Some(Some(BoolOp::Add));
            }
            if flyout_row(ui, &skin, icon::SUBTRACT, &tr("bool-subtract"), &key("bool-subtract"), false, why_not(app, "bool-subtract")) {
                act = Some(Some(BoolOp::Subtract));
            }
            if flyout_row(ui, &skin, icon::INTERSECT, &tr("bool-intersect"), &key("bool-intersect"), false, why_not(app, "bool-intersect")) {
                act = Some(Some(BoolOp::Intersect));
            }
            if flyout_row(ui, &skin, icon::EXCLUDE, &tr("bool-separate"), &key("bool-separate"), false, why_not(app, "bool-separate")) {
                act = Some(None);
            }
            ui.add_space(4.0);
            ui.label(RichText::new(tr("combine-hint")).small().color(skin.muted));
        });
        match act {
            Some(Some(op)) => {
                app.combine(op);
                app.flyout = None;
            }
            Some(None) => {
                app.separate();
                app.flyout = None;
            }
            None if close => app.flyout = None,
            None => {}
        }
    }
    family_button(app, ui, &MEASURE);
}

/// How the open projects share their strip.
#[derive(Debug, PartialEq)]
pub(crate) struct TabPlan {
    /// The tabs that are shown, each with its width.
    pub shown: Vec<(usize, f32)>,
    /// Not all of them fit: a button lists every project.
    pub list: bool,
}

/// Tabs are made narrower before any is left out, and the one in front is
/// always among those shown. `least` is the narrowest a tab may be and
/// `list` the room the button with the whole list takes.
pub(crate) fn plan_tabs(wanted: &[f32], active: usize, room: f32, least: f32, gap: f32, list: f32) -> TabPlan {
    let count = wanted.len();
    let gaps = gap * count.saturating_sub(1) as f32;
    if wanted.iter().sum::<f32>() + gaps <= room {
        return TabPlan { shown: wanted.iter().copied().enumerate().collect(), list: false };
    }
    if least * count as f32 + gaps <= room {
        let each = (room - gaps) / count as f32;
        return TabPlan { shown: wanted.iter().map(|w| w.min(each)).enumerate().collect(), list: false };
    }
    let fits = (((room - list) / (least + gap)).floor().max(1.0) as usize).min(count);
    let mut shown: Vec<usize> = (0..fits).collect();
    if active >= fits && active < count {
        shown[fits - 1] = active;
    }
    let each = ((room - list) / fits as f32 - gap).max(least);
    TabPlan { shown: shown.into_iter().map(|i| (i, wanted[i].min(each))).collect(), list: true }
}

/// The strip of open projects above the views, with the command search at
/// its right end. In a narrow window the search shrinks to its icon, then
/// the tabs get narrower, then the rest goes into a list.
pub fn tab_strip(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let skin = app.skin.clone();
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let mut go = None;
        let mut close = None;
        let titles: Vec<String> = (0..app.tabs.len()).map(|i| app.tab_title(i)).collect();
        let wanted: Vec<f32> = titles.iter().map(|t| (ui.painter().layout_no_wrap(t.clone(), skin.font(13.0), skin.text).size().x + 58.0).clamp(110.0, 220.0)).collect();
        // The new-project button and the search share the row.
        let room = ui.available_width() - SMALL - 12.0;
        let wide = wanted.iter().sum::<f32>() + 2.0 * wanted.len() as f32 + 250.0 <= room;
        let plan = plan_tabs(&wanted, app.active_tab, room - if wide { 250.0 } else { SMALL + 4.0 }, 72.0, 2.0, SMALL + 2.0);
        for (i, width) in plan.shown {
            let active = i == app.active_tab;
            let title = &titles[i];
            let dirty = app.tab_dirty(i);
            let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 29.0), egui::Sense::click());
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, title));
            let painter = ui.painter_at(rect);
            if active {
                painter.rect_filled(rect, egui::CornerRadius { nw: 6, ne: 6, sw: 0, se: 0 }, skin.background);
                painter.hline(rect.x_range(), rect.top() + 1.0, egui::Stroke::new(2.0, skin.accent));
            } else if response.hovered() {
                painter.rect_filled(rect, 6.0, skin.hover);
            }
            if response.has_focus() {
                painter.rect_stroke(rect.shrink(1.0), 6.0, ui.visuals().selection.stroke, egui::StrokeKind::Inside);
            }
            let ink = if active { skin.text } else { skin.muted };
            let mut x = rect.left() + 12.0;
            if dirty {
                painter.circle_filled(egui::pos2(x + 3.0, rect.center().y), 3.5, skin.accent);
                x += 12.0;
            }
            // The right end of a tab closes it; a long name is cut short there.
            let cross = egui::Rect::from_min_max(egui::pos2(rect.right() - SMALL, rect.top()), rect.max);
            let mut job = egui::text::LayoutJob::simple_singleline(title.clone(), skin.font(13.0), ink);
            job.wrap = egui::text::TextWrapping::truncate_at_width((cross.left() - x).max(8.0));
            let galley = painter.layout_job(job);
            let cut = galley.elided;
            painter.galley(egui::pos2(x, rect.center().y - galley.size().y / 2.0), galley, ink);
            let over_cross = response.hover_pos().is_some_and(|p| cross.contains(p));
            if over_cross {
                painter.rect_filled(egui::Rect::from_center_size(cross.center(), Vec2::splat(20.0)), 4.0, skin.hover);
            }
            if active || response.hovered() {
                painter.text(cross.center(), egui::Align2::CENTER_CENTER, icon::X, skin.font(12.0), if over_cross { skin.text } else { skin.muted });
            }
            if response.clicked() {
                if over_cross {
                    close = Some(i);
                } else {
                    go = Some(i);
                }
            }
            if response.middle_clicked() {
                close = Some(i);
            }
            match app.tab_path(i) {
                Some(path) => drop(response.on_hover_text(path.display().to_string())),
                None if cut => drop(response.on_hover_text(title)),
                None => {}
            }
        }
        if plan.list {
            let name = tr("tab-list");
            let button = egui::Button::new(RichText::new(icon::CARET_DOWN).color(skin.muted)).frame(false).min_size(Vec2::splat(SMALL));
            let (response, _) = egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
                for (i, title) in titles.iter().enumerate() {
                    let mark = if app.tab_dirty(i) { "•  " } else { "" };
                    if ui.selectable_label(i == app.active_tab, format!("{mark}{title}")).clicked() {
                        go = Some(i);
                        ui.close();
                    }
                }
            });
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
            response.on_hover_text(name);
        }
        let plus = ui.add(egui::Button::new(RichText::new(icon::PLUS).size(app.skin.sized(14.0))).frame(false).min_size(Vec2::splat(SMALL)));
        plus.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("tab-new")));
        if plus.on_hover_text(tr("tab-new")).clicked() {
            app.guarded(Pending::New, &ctx);
        }
        if let Some(i) = go {
            app.switch_tab(i);
        }
        if let Some(i) = close {
            app.guarded(Pending::CloseTab(i), &ctx);
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(6.0);
            let keys = crate::command::key_of(app, "help-commands").map(|(m, k)| shortcut_text(ui, m, k));
            let button = if wide {
                let text = RichText::new(format!("{}   {}", icon::MAGNIFYING_GLASS, tr("find-command"))).color(skin.muted);
                let button = egui::Button::new(text).min_size(Vec2::new(210.0, 24.0));
                match &keys {
                    Some(keys) => button.shortcut_text(keys.clone()),
                    None => button,
                }
            } else {
                egui::Button::new(RichText::new(icon::MAGNIFYING_GLASS).color(skin.muted)).min_size(Vec2::splat(SMALL))
            };
            let response = ui.add(button);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("find-command")));
            // Without its words the button says them when pointed at.
            let tip = if wide { tr("find-command-hint") } else { format!("{}  {}\n{}", tr("find-command"), keys.unwrap_or_default(), tr("find-command-hint")) };
            if response.on_hover_text(tip).clicked() {
                crate::command::toggle(app);
            }
        });
    });
}

/// The size of a toolbar button: room for an icon over its name.
pub const TOOL_BUTTON: Vec2 = Vec2::new(64.0, 40.0);
/// The same with the names turned off in Settings.
const TOOL_BUTTON_BARE: Vec2 = Vec2::new(40.0, 34.0);

pub fn tool_size(app: &App) -> Vec2 {
    if tool_names(app) { TOOL_BUTTON } else { TOOL_BUTTON_BARE }
}

/// Whether the toolbar shows a name under each icon: it is asked for in
/// Settings and there is room for it.
fn tool_names(app: &App) -> bool {
    app.settings.tool_names && !app.access.tight_tools
}

/// A toolbar button: an icon with its name under it.
pub fn tool_button(app: &App, ui: &mut Ui, glyph: &str, name: &str, active: bool) -> egui::Response {
    let skin = &app.skin;
    let (rect, response) = ui.allocate_exact_size(tool_size(app), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, name));
    let rect = rect.shrink2(Vec2::new(4.0, 0.0));
    let painter = ui.painter();
    if active {
        painter.rect_filled(rect, skin.radius, skin.tint());
        // The accent bar marks the tool in use.
        let bar = egui::Rect::from_min_size(rect.left_top() + Vec2::new(-4.0, 6.0), Vec2::new(3.0, rect.height() - 12.0));
        painter.rect_filled(bar, 2.0, skin.accent);
    } else if response.hovered() {
        painter.rect_filled(rect, skin.radius, skin.hover);
    }
    let color = if active { skin.accent_2 } else if response.hovered() { skin.text } else { skin.muted };
    if !tool_names(app) {
        painter.text(rect.center(), egui::Align2::CENTER_CENTER, glyph, skin.font(19.0), color);
        return response.on_hover_text(name);
    }
    painter.text(rect.center() - Vec2::new(0.0, 6.0), egui::Align2::CENTER_CENTER, glyph, skin.font(19.0), color);
    // A long word in some language is made smaller rather than cut.
    let font = egui::FontId::proportional(skin.small_size());
    let galley = painter.layout_no_wrap(name.to_owned(), font.clone(), color);
    let room = rect.width() - 2.0;
    let galley = if galley.size().x > room { painter.layout_no_wrap(name.to_owned(), egui::FontId::proportional(font.size * room / galley.size().x), color) } else { galley };
    painter.galley(egui::pos2(rect.center().x - galley.size().x / 2.0, rect.bottom() - 8.0 - galley.size().y / 2.0), galley, color);
    response
}

/// A small question mark that opens the manual at a section.
/// `about` is what it stands beside: several of them are in sight at once.
pub fn help_button(ui: &mut Ui, section: &'static str, about: &str) {
    let weak = ui.visuals().weak_text_color();
    let response = ui.add(egui::Button::new(RichText::new(icon::QUESTION).color(weak)).frame(false)).on_hover_text(tr("help-here"));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, crate::access::of(about.trim_end_matches('…'), &tr("help-here"))));
    if response.clicked() {
        crate::manual::ask(ui.ctx(), section);
    }
}

fn divider(ui: &mut Ui) {
    // Where the row wraps, a line would be as tall as the whole block.
    if ui.layout().main_wrap() {
        ui.add_space(10.0);
        return;
    }
    ui.add_space(4.0);
    ui.separator();
    ui.add_space(4.0);
}

/// The side of the smallest button in a bar.
const SMALL: f32 = 28.0;

/// One thing in the options bar: a name with its field, a button, a line
/// between two groups. In a bar that is too short a whole one goes behind
/// the "…" button; a name is never parted from its field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Opt {
    Line,
    /// A size of the shape that is being pulled up.
    Live(crate::typing::Size),
    Corner,
    /// Close the line that is being drawn.
    Loop,
    Done,
    Cancel,
    /// Points, edges or faces, in Edit mode.
    Elements,
    Measured,
    Wall,
    OpenTop,
    Infill,
    Segments,
    /// The thickness and height of a wall drawn along a line.
    Thickness,
    Height,
    /// Width, depth and height of a box.
    Side(usize),
    Diameter,
    TopDiameter,
    Sides,
    /// The three sizes of an oval.
    Across(usize),
    Words,
    Font,
    TextSize,
    TextThickness,
    TextBevel,
    TextRound,
    TextWeight,
    TextBend,
}

/// What the options bar holds now: only what the tool or the drawing in
/// hand can use. Nothing here is ever grey.
pub(crate) fn options_now(app: &App) -> Vec<Opt> {
    use Opt::*;
    // A shape being pulled up shows its live numbers, which can be typed.
    if let Draft::Pull { profile, .. } = &app.draft {
        let mut list: Vec<Opt> = crate::typing::sizes(app).iter().map(|s| Live(*s)).collect();
        if matches!(profile, Profile::Rect { .. }) {
            list.push(Corner);
        }
        list.extend([Line, Done, Cancel]);
        return list;
    }
    let hollow = app.settings.params.wall > 0.0;
    let fill: &[Opt] = if hollow { &[Wall, OpenTop, Infill] } else { &[Wall] };
    let mut list = Vec::new();
    match app.tool {
        Tool::Select | Tool::Lasso if app.mode == Mode::Edit => list.push(Elements),
        // What is done to parts is in the Modify menu, the ring and Combine.
        Tool::Select | Tool::Lasso => {}
        Tool::Measure => list.extend((app.measure.len() == 2).then_some(Measured)),
        Tool::Rect | Tool::Polygon => list.extend(fill),
        Tool::Circle => {
            list.extend(fill);
            list.push(Segments);
        }
        Tool::Wall => list.extend([Thickness, Height]),
        Tool::Pen => {}
        Tool::Box => {
            list.extend([Side(0), Side(1), Side(2), Line]);
            list.extend(fill);
        }
        tool @ (Tool::Cylinder | Tool::Cone | Tool::Pyramid | Tool::Prism | Tool::Sphere) => {
            list.push(Diameter);
            list.extend((tool == Tool::Cone).then_some(TopDiameter));
            list.extend((tool != Tool::Sphere).then_some(Height));
            list.push(if matches!(tool, Tool::Pyramid | Tool::Prism) { Sides } else { Segments });
            list.push(Line);
            list.extend(fill);
        }
        Tool::Ellipsoid => {
            list.extend([Across(0), Across(1), Across(2), Segments, Line]);
            list.extend(fill);
        }
        Tool::Text => list.extend([Words, Font, TextSize, TextThickness, TextBevel, TextRound, TextWeight, TextBend]),
    }
    // A line being drawn can also be ended here.
    if let Draft::Points { pts, .. } = &app.draft {
        list.push(Line);
        list.extend((app.tool != Tool::Polygon && crate::pen::can_close(app)).then_some(Loop));
        list.extend((pts.len() > 1).then_some(Done));
        list.push(Cancel);
    }
    list
}

/// What is being drawn is done: a line goes on to its height or becomes a
/// path, a shape being pulled up is made.
fn finish(app: &mut App, close: bool) {
    if matches!(app.draft, Draft::Points { .. }) {
        let (index, at) = app.typing.at.unwrap_or((app.active_view, app.view_rects[app.active_view].center()));
        let cam = app.views[index];
        crate::pen::finish(app, at, &cam, app.view_rects[index], close);
    } else {
        app.commit_draft();
    }
}

/// Draw one of them.
fn option(app: &mut App, ui: &mut Ui, opt: Opt) {
    let p = &mut app.settings.params;
    // A diameter is shown, a radius is kept.
    let across = |ui: &mut Ui, key: &str, radius: &mut f64| {
        let mut d = *radius * 2.0;
        if labelled_mm(ui, &tr(key), &mut d).changed() {
            *radius = d / 2.0;
        }
    };
    match opt {
        Opt::Line => divider(ui),
        Opt::Live(size) => {
            let mut n = crate::typing::value(app, size);
            if labelled_mm(ui, &tr(crate::typing::name(app, size)), &mut n).changed() {
                crate::typing::fix(app, size, n);
            }
        }
        Opt::Corner => {
            if let Draft::Pull { profile: Profile::Rect { radius, .. }, .. } = &mut app.draft {
                labelled_mm(ui, &tr("label-corner"), radius);
            }
        }
        Opt::Done => {
            if ui.button(format!("{}  {}", icon::CHECK_CIRCLE, tr("action-done"))).clicked() {
                finish(app, false);
            }
        }
        Opt::Loop => {
            if ui.button(format!("{}  {}", icon::CIRCLE_NOTCH, tr("pie-close-loop"))).clicked() {
                finish(app, true);
            }
        }
        Opt::Cancel => {
            if ui.button(tr("action-cancel")).clicked() {
                app.draft = Draft::None;
            }
        }
        Opt::Elements => crate::edit::options(app, ui),
        Opt::Measured => {
            if let [a, b] = app.measure[..] {
                ui.label(strong(crate::measure!("{:.3} mm", (b - a).length()), app.skin.sized(13.0)));
            }
        }
        Opt::Wall => {
            ui.label(RichText::new(tr("label-wall")).weak());
            ui.add(crate::number::mm(&mut p.wall).speed(0.1).range(0.0..=1000.0).max_decimals(2).suffix(crate::i18n::units(" mm"))).on_hover_text(tr("hint-wall"));
        }
        Opt::OpenTop => drop(crate::ui::checkbox(ui, &mut p.open_top, tr("label-open-top"))),
        Opt::Infill => {
            ui.label(RichText::new(tr("label-infill")).weak());
            ui.add(crate::number::plain(&mut p.infill).speed(1.0).range(0.0..=100.0).max_decimals(0).suffix(" %")).on_hover_text(tr("hint-infill"));
        }
        Opt::Segments => {
            ui.label(RichText::new(tr("label-segments")).weak());
            ui.add(crate::number::plain(&mut p.segments).range(6..=360)).on_hover_text(tr("hint-segments"));
        }
        Opt::Thickness => {
            // Nothing set yet: the thickness a wall is drawn with then.
            let mut thick = if p.wall > 0.0 { p.wall } else { 1.2 };
            if labelled_mm(ui, &tr("label-wall"), &mut thick).changed() {
                p.wall = thick;
            }
        }
        Opt::Height => drop(labelled_mm(ui, &tr("label-height"), &mut p.height)),
        Opt::Side(i) => drop(labelled_mm(ui, &tr(["label-width", "label-depth", "label-height"][i % 3]), &mut p.size[i % 3])),
        Opt::Diameter => across(ui, "label-diameter", &mut p.radius),
        Opt::TopDiameter => across(ui, "label-top-diameter", &mut p.top_radius),
        Opt::Sides => {
            ui.label(RichText::new(tr("label-sides")).weak());
            ui.add(crate::number::plain(&mut p.sides).range(3..=64));
        }
        Opt::Across(i) => across(ui, ["label-width", "label-depth", "label-height"][i % 3], &mut p.radii[i % 3]),
        _ => text_control(ui, opt, &app.fonts, &mut p.text, &mut p.font, &mut p.text_size, &mut p.text_height, &mut p.text_style),
    }
}

/// How many things in a row fit before the rest must go behind the "…"
/// button, which then needs `more` room for itself.
pub(crate) fn fit(sizes: &[f32], room: f32, gap: f32, more: f32) -> usize {
    let all: f32 = sizes.iter().sum::<f32>() + gap * sizes.len().saturating_sub(1) as f32;
    if all <= room + 0.5 {
        return sizes.len();
    }
    let mut used = 0.0;
    let mut count = 0;
    for size in sizes {
        if used + size + gap + more > room + 0.5 {
            break;
        }
        used += size + gap;
        count += 1;
    }
    count
}

/// The room one of them takes, found by laying it out where nothing is
/// seen or pointed at. `wrap` is the width of a column it must fit in.
fn measure(app: &mut App, ui: &mut Ui, n: usize, opt: Opt, wrap: Option<f32>) -> Vec2 {
    let far = egui::pos2(0.0, -100_000.0);
    let (size, layout) = match wrap {
        Some(width) => (Vec2::new(width, ui.spacing().interact_size.y), Layout::left_to_right(Align::Center).with_main_wrap(true)),
        None => (Vec2::new(100_000.0, ui.available_height()), Layout::left_to_right(Align::Center)),
    };
    let mut child = ui.new_child(egui::UiBuilder::new().id_salt(("measure", n)).max_rect(egui::Rect::from_min_size(far, size)).layout(layout).invisible());
    option(app, &mut child, opt);
    child.min_rect().size()
}

fn more_id() -> egui::Id {
    egui::Id::unique("options-more")
}

/// Esc closes the list behind "…" before it does anything else.
pub fn more_keys(ctx: &egui::Context) {
    // It went with its bar, when that was hidden or moved while it was open.
    let drawn = ctx.data(|d| d.get_temp::<u64>(more_id().with("drawn")));
    if drawn.is_none_or(|n| n + 2 < ctx.cumulative_pass_nr()) {
        ctx.data_mut(|d| d.insert_temp(more_id(), false));
    }
    if ctx.data(|d| d.get_temp::<bool>(more_id())).unwrap_or(false) && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        ctx.data_mut(|d| d.insert_temp(more_id(), false));
    }
}

/// The "…" button, and behind it what did not fit.
fn more(app: &mut App, ui: &mut Ui, rest: &[Opt]) {
    let ctx = ui.ctx().clone();
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(more_id().with("drawn"), pass));
    let mut open = ctx.data(|d| d.get_temp::<bool>(more_id())).unwrap_or(false);
    let name = tr("options-more");
    let response = ui.add(egui::Button::new(RichText::new(icon::DOTS_THREE).size(app.skin.sized(16.0))).selected(open).min_size(Vec2::splat(SMALL)));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
    if response.clicked() {
        open = !open;
    }
    let response = if open { response } else { response.on_hover_text(name) };
    // Fields are typed in and lists opened in it, so it is closed by hand:
    // a press on the window behind it, the button again, or Esc.
    let shown = egui::Popup::from_response(&response).open_bool(&mut open).close_behavior(egui::PopupCloseBehavior::IgnoreClicks).show(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 8.0);
        for opt in rest.iter().filter(|o| **o != Opt::Line) {
            ui.horizontal(|ui| option(app, ui, *opt));
        }
    });
    if let Some(shown) = shown {
        let pressed = ctx.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten());
        let behind = |at| ctx.layer_id_at(at).is_none_or(|layer| layer.order < egui::Order::Foreground);
        if pressed.is_some_and(|at| !shown.response.rect.contains(at) && !response.rect.contains(at) && behind(at)) {
            open = false;
        }
    }
    ctx.data_mut(|d| d.insert_temp(more_id(), open));
}

/// What stands first in the bar wherever it is: back and forward, and the
/// name of what is in hand.
fn options_head(app: &mut App, ui: &mut Ui) {
    ui.spacing_mut().item_spacing.x = 6.0;
    let large = app.skin.sized(16.0);
    let quick = |ui: &mut Ui, why: Option<String>, glyph: &str, name: String| {
        let response = ui.add_enabled(why.is_none(), egui::Button::new(RichText::new(glyph).size(large)).frame(false).min_size(Vec2::splat(SMALL)));
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, why.is_none(), &name));
        response.on_hover_text(&name).on_disabled_hover_text(why.unwrap_or_default()).clicked()
    };
    if quick(ui, why_not(app, "edit-undo"), icon::ARROW_COUNTER_CLOCKWISE, tr("edit-undo")) {
        app.undo();
    }
    if quick(ui, why_not(app, "edit-redo"), icon::ARROW_CLOCKWISE, tr("edit-redo")) {
        app.redo();
    }
    divider(ui);
    // Reshaping a part is what is in hand then, whichever tool picks.
    let (glyph, name) = if app.mode == Mode::Edit && app.draft == Draft::None {
        (icon::PENCIL_SIMPLE, tr("mode-edit"))
    } else {
        let info = tool_info(app.tool);
        (info.icon, tr(info.key))
    };
    egui::Frame::new().fill(app.skin.tint()).corner_radius(app.skin.radius).inner_margin(egui::Margin::symmetric(10, 4)).show(ui, |ui| {
        ui.add(egui::Label::new(RichText::new(format!("{glyph}  {name}")).color(app.skin.accent_2)).extend());
    });
    help_button(ui, crate::manual::for_tool(app), &name);
    ui.add_space(4.0);
}

/// The options bar along the top or bottom: one row. What does not fit
/// goes behind "…".
pub fn options_bar(app: &mut App, ui: &mut Ui) {
    ui.horizontal_centered(|ui| {
        options_head(app, ui);
        let list = options_now(app);
        let sizes: Vec<f32> = list.iter().enumerate().map(|(n, opt)| measure(app, ui, n, *opt, None).x).collect();
        let gap = ui.spacing().item_spacing.x;
        let mut shown = fit(&sizes, ui.available_width(), gap, SMALL + gap);
        // No line between the last one and the button.
        while shown < list.len() && shown > 0 && list[shown - 1] == Opt::Line {
            shown -= 1;
        }
        for opt in &list[..shown] {
            option(app, ui, *opt);
        }
        rest_of(app, ui, &list[shown..]);
    });
}

/// The same down a side of the window: one under the other, as far as
/// there is room.
pub fn options_column(app: &mut App, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| options_head(app, ui));
    ui.spacing_mut().item_spacing.x = 6.0;
    let list: Vec<Opt> = options_now(app).into_iter().filter(|opt| *opt != Opt::Line).collect();
    let width = ui.available_width();
    let sizes: Vec<f32> = list.iter().enumerate().map(|(n, opt)| measure(app, ui, n, *opt, Some(width)).y).collect();
    let gap = ui.spacing().item_spacing.y;
    let shown = fit(&sizes, ui.available_height(), gap, SMALL + gap);
    for opt in &list[..shown] {
        ui.horizontal_wrapped(|ui| option(app, ui, *opt));
    }
    rest_of(app, ui, &list[shown..]);
}

fn rest_of(app: &mut App, ui: &mut Ui, rest: &[Opt]) {
    if rest.iter().any(|opt| *opt != Opt::Line) {
        more(app, ui, rest);
    } else {
        ui.ctx().data_mut(|d| d.insert_temp(more_id(), false));
    }
}

/// The same things for a window, where they wrap as its width allows.
pub fn options_items(app: &mut App, ui: &mut Ui) {
    options_head(app, ui);
    for opt in options_now(app) {
        option(app, ui, opt);
    }
}

#[allow(clippy::too_many_arguments)]
fn text_control(ui: &mut Ui, opt: Opt, fonts: &crate::fonts::SystemFonts, text: &mut String, font: &mut String, size: &mut f64, height: &mut f64, style: &mut gp_kernel::text::TextStyle) {
    let small = |ui: &mut Ui, key: &str, hint: &str, value: &mut f64, low: f64| {
        ui.label(RichText::new(tr(key)).weak());
        ui.add(crate::number::mm(value).speed(0.05).range(low..=20.0).max_decimals(2).suffix(crate::i18n::units(" mm"))).on_hover_text(tr(hint));
    };
    // In a narrow column the wide fields give way.
    let room = ui.available_width();
    match opt {
        Opt::Words => drop(crate::start::seen(ui.add(egui::TextEdit::singleline(text).desired_width(room.min(160.0))), "text-words")),
        Opt::Font => {
            egui::ComboBox::from_id_salt("font").selected_text(font.clone()).width(room.min(150.0)).show_ui(ui, |ui| {
                for name in fonts.names() {
                    ui.selectable_value(font, name.to_owned(), name);
                }
            });
        }
        Opt::TextSize => drop(labelled_mm(ui, &tr("label-size"), size)),
        Opt::TextThickness => drop(labelled_mm(ui, &tr("label-text-thickness"), height).on_hover_text(tr("hint-text-thickness"))),
        Opt::TextBevel => small(ui, "label-text-bevel", "hint-text-bevel", &mut style.bevel, 0.0),
        Opt::TextRound => small(ui, "label-text-round", "hint-text-round", &mut style.round, 0.0),
        Opt::TextWeight => small(ui, "label-text-weight", "hint-text-weight", &mut style.weight, -5.0),
        Opt::TextBend => {
            ui.label(RichText::new(tr("label-text-bend")).weak());
            ui.horizontal(|ui| {
                for (axis, hint) in ["hint-text-bend-x", "hint-text-bend-y", "hint-text-bend-z"].into_iter().enumerate() {
                    ui.add(crate::number::plain(&mut style.bend[axis]).speed(1.0).range(-360.0..=360.0).max_decimals(0).prefix(["X ", "Y ", "Z "][axis]).suffix("°")).on_hover_text(tr(hint));
                }
            });
        }
        _ => {}
    }
}

/// The one line that says what to do now.
pub fn hint_key(app: &App) -> String {
    use gp_kernel::edit::ElementKind;
    if app.form.as_ref().is_some_and(|f| f.pick.is_some()) {
        return "form-click".into();
    }
    if crate::filaments::brushing(app) {
        return "hint-surfaces".into();
    }
    match (&app.draft, app.tool) {
        (Draft::Pull { .. }, _) => "hint-pull".into(),
        (Draft::Points { .. }, Tool::Pen) => "hint-pen".into(),
        (Draft::Points { .. }, _) => "hint-points".into(),
        (Draft::Footprint { .. }, _) => "hint-footprint".into(),
        (Draft::None, _) if crate::path_edit::editing(app).is_some() => if app.path_edit.adding { "path-status-slice" } else if app.path_edit.slice.is_some() { "path-status-sliced" } else { "path-status" }.into(),
        (_, Tool::Lasso) if app.mode == Mode::Edit => "edit-status-lasso".into(),
        (_, Tool::Select) if app.mode == Mode::Edit => match (app.edit.selected.is_empty(), app.edit.kind) {
            (false, _) => "edit-status-selected",
            (_, ElementKind::Vertex) => "edit-status-points",
            (_, ElementKind::Edge) => "edit-status-edges",
            (_, ElementKind::Face) => "edit-status-faces",
        }
        .into(),
        (_, tool) => format!("{}-hint", tool_info(tool).key),
    }
}

/// What else can be done at this moment, shown over the hint.
fn hint_more(app: &App) -> Option<&'static str> {
    Some(match (&app.draft, app.tool) {
        (Draft::Pull { .. }, _) => "hint-more-pull",
        (Draft::Footprint { .. }, _) => "hint-more-typing",
        (Draft::Points { .. }, _) | (_, Tool::Wall | Tool::Polygon | Tool::Pen) => "hint-more-points",
        _ if crate::path_edit::editing(app).is_some() => "hint-more-path",
        (_, Tool::Select | Tool::Lasso) if app.mode == Mode::Edit => "hint-more-edit",
        (_, Tool::Select | Tool::Lasso) => "hint-more-select",
        (_, Tool::Measure) => "hint-more-measure",
        (_, Tool::Text) => return None,
        _ => "hint-more-solid",
    })
}

/// The steps offered for the grid; any other can be typed.
pub const GRID_STEPS: [f64; 5] = [0.1, 0.5, 1.0, 5.0, 10.0];

/// Choose what drawing and moving snap to.
fn grid_menu(app: &mut App, ui: &mut Ui) {
    ui.set_min_width(170.0);
    for step in GRID_STEPS {
        let here = app.settings.snap && app.settings.grid_step == step;
        if ui.selectable_label(here, crate::measure!("{step} mm")).clicked() {
            app.set_grid(step);
            ui.close();
        }
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("grid-other")).weak());
        let mut step = app.settings.grid_step;
        if ui.add(crate::number::mm(&mut step).speed(0.05).range(0.1..=100.0).max_decimals(2).suffix(crate::i18n::units(" mm"))).changed() {
            app.set_grid(step);
        }
    });
    ui.separator();
    crate::ui::checkbox(ui, &mut app.settings.snap, tr("view-snap"));
}

/// What a short status bar keeps beside the hint, the grid step and the
/// number of parts: (the pointer's place, the words beside the marks).
/// The place gives way first; then the marks stand alone and say their
/// words when pointed at.
pub(crate) fn status_fit(room: f32, place: f32, words: f32) -> (bool, bool) {
    if place + words <= room {
        (true, true)
    } else {
        (false, words <= room)
    }
}

pub fn status_bar(app: &mut App, ui: &mut Ui) {
    ui.horizontal_centered(|ui| {
        let skin = app.skin.clone();
        let hint = tr(&hint_key(app));
        // What stands at the right, with the room each takes.
        let step = ui.spacing().item_spacing.x * 2.0 + 8.0;
        let width = |text: &str, style: egui::TextStyle| ui.painter().layout_no_wrap(text.to_owned(), style.resolve(ui.style()), skin.text).size().x + step;
        let counts = trf("status-counts", &[&app.doc.parts.len()]);
        let broken = app.doc.parts.iter().filter(|p| app.scene.built(p.id).is_some_and(|b| !b.report.is_printable())).count();
        let state = if app.doc.parts.is_empty() {
            // Nothing to judge yet.
            None
        } else if broken > 0 {
            Some((icon::WARNING, trf("status-broken", &[&broken]), skin.danger, None))
        } else {
            Some((icon::CHECK_CIRCLE, tr("status-watertight"), skin.success, Some(tr("status-watertight-hint"))))
        };
        let place = app.cursor.map(|c| format!("X {:8.2}   Y {:8.2}   Z {:8.2}", c.x, c.y, c.z));
        let grid = if app.settings.snap { trf("grid-step", &[&app.settings.grid_step]) } else { tr("grid-off") };
        let grid = format!("{}  {grid}  {}", icon::MAGNET, icon::CARET_UP);
        let words = state.as_ref().map_or(0.0, |s| width(&format!("{}  {}", icon::WARNING, s.1), egui::TextStyle::Body));
        // The hint keeps a third of the bar at the least.
        let room = ui.available_width() * 0.67 - width(&counts, egui::TextStyle::Body) - width(&grid, egui::TextStyle::Body);
        let (show_place, show_words) = status_fit(room, place.as_ref().map_or(0.0, |p| width(p, egui::TextStyle::Monospace)), words);
        // A mark, with its words beside it or kept for when it is pointed at.
        let mark = |ui: &mut Ui, glyph: &str, text: &str, color, more: Option<&String>| {
            let shown = if show_words { format!("{glyph}  {text}") } else { glyph.to_owned() };
            let response = ui.label(RichText::new(shown).color(color));
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
            match (show_words, more) {
                (true, Some(more)) => response.on_hover_text(more),
                (true, None) => response,
                (false, Some(more)) => response.on_hover_text(format!("{text}\n{more}")),
                (false, None) => response.on_hover_text(text),
            };
            ui.separator();
        };
        // The counts on the right come first; the hint gets what is left
        // and is cut short when a long language does not fit.
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // Always there and always as wide: the way to the messages.
            let unread = app.terminal.unread;
            let (ink, about) = if unread > 0 { (skin.danger, trf("terminal-unread", &[&unread])) } else { (skin.muted, tr("terminal-open-hint")) };
            let button = ui.add(egui::Button::new(RichText::new(icon::TERMINAL).color(ink)).frame(false));
            if crate::access::tip(button, about).clicked() {
                crate::terminal::toggle(app);
            }
            ui.separator();
            // Somebody else works here too: that is never out of sight.
            if let Some(changes) = app.guest.as_ref().map(|g| g.changes) {
                let who = crate::together::who(app);
                let button = egui::Button::new(RichText::new(format!("{}  {}", icon::USERS, tr("guest"))).color(skin.accent_2)).frame(false);
                let shown = egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
                    ui.label(trf("guest-about", &[&who, &changes]));
                    ui.separator();
                    if ui.button(tr("guest-stop")).clicked() {
                        crate::together::leave(app);
                        ui.close();
                    }
                });
                shown.0.on_hover_text(trf("guest-about", &[&who, &changes]));
                ui.separator();
            }
            let tris = app.scene.triangle_count();
            ui.label(RichText::new(counts.as_str()).color(skin.muted)).on_hover_text(trf("status-triangles", &[&tris]));
            ui.separator();
            if let Some((glyph, text, color, more)) = &state {
                mark(ui, glyph, text, *color, more.as_ref());
            }
            if let Some(place) = place.filter(|_| show_place) {
                ui.label(RichText::new(place).monospace().color(skin.muted));
                ui.separator();
            }
            let text = RichText::new(grid.as_str()).color(if app.settings.snap { skin.accent_2 } else { skin.muted });
            // The number is typed in the menu, so only a click outside closes it.
            let button = egui::Button::new(text).frame(false);
            let config = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
            egui::containers::menu::MenuButton::from_button(button).config(config).ui(ui, |ui| grid_menu(app, ui)).0.on_hover_text(tr("grid-hint"));
            ui.separator();
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(egui::Label::new(RichText::new(hint.as_str()).color(skin.muted)).truncate()).on_hover_ui(|ui| {
                    ui.set_max_width(360.0);
                    ui.label(hint.as_str());
                    if let Some(more) = hint_more(app) {
                        ui.label(RichText::new(tr(more)).color(skin.muted));
                    }
                });
            });
        });
    });
}

pub fn dialogs(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    crate::manual::answer(app, &ctx);
    let skin = app.skin.clone();
    let frame = skin.window();
    if app.confirm_discard.is_some() {
        // Some(true) saves what is ticked, Some(false) saves nothing.
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("discard")).frame(frame).show(&ctx, |ui| {
            let Some(question) = app.confirm_discard.as_mut() else { return };
            ui.set_width(400.0f32.min(ui.ctx().content_rect().width() - 60.0));
            if let [only] = &question.projects[..] {
                ui.label(strong(trf("discard-title-one", &[&only.name]), skin.sized(15.0)));
                ui.add_space(4.0);
                ui.label(tr("discard-body"));
            } else {
                ui.label(strong(tr("discard-title"), skin.sized(15.0)));
                ui.add_space(4.0);
                ui.label(trf("discard-body-many", &[&question.projects.len()]));
                ui.add_space(8.0);
                egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                    for project in &mut question.projects {
                        crate::ui::checkbox(ui, &mut project.save, project.name.as_str());
                    }
                });
            }
            ui.add_space(12.0);
            let any = question.projects.iter().any(|p| p.save);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add_enabled_ui(any, |ui| primary_button(ui, &app.skin, &tr("discard-save"))).inner.on_disabled_hover_text(tr("discard-none-ticked")).clicked() {
                    answer = Some(true);
                }
                if ui.button(tr("discard-drop")).clicked() {
                    answer = Some(false);
                }
                if ui.button(tr("action-cancel")).clicked() {
                    app.confirm_discard = None;
                }
            });
        });
        if let Some(save) = answer {
            app.answer_unsaved(save, &ctx, App::pick_save_path);
        }
    }
    crate::update::show(app, &ctx, frame);
    crate::licence::show(app, &ctx, frame);
    let mut more = false;
    if app.show_about {
        egui::Window::new(tr("help-about")).frame(frame).collapsible(false).resizable(false).open(&mut app.show_about).show(&ctx, |ui| {
            crate::access::kept(ui, "about", |ui| {
                ui.label(strong(tr("app-name"), skin.sized(18.0)));
                ui.label(RichText::new(format!("{} {}", tr("about-version"), env!("CARGO_PKG_VERSION"))).weak());
                ui.add_space(6.0);
                ui.label(tr("about-body"));
                ui.label(RichText::new(COPYRIGHT).weak());
                ui.add_space(6.0);
                ui.label(crate::licence::short(&app.licence));
                more = ui.link(tr("help-licence")).clicked();
                crate::coffee::line(app.licence.held(), &skin, ui);
            });
        });
    }
    if more {
        app.show_about = false;
        crate::licence::open(app);
    }
    if app.show_shortcuts {
        let mut change = false;
        let list: Vec<(&str, String)> = crate::command::keys(app).into_iter().map(|(name, m, k)| (name, shortcut_text(ui, m, k))).collect();
        let room = ctx.content_rect();
        egui::Window::new(tr("help-shortcuts")).frame(frame).collapsible(false).resizable(false).open(&mut app.show_shortcuts).show(&ctx, |ui| {
            crate::access::kept(ui, "keys", |ui| {
                // Never wider than the window it lies in.
                ui.set_max_width((room.width() - 80.0).min(560.0));
                ui.add(egui::Label::new(tr(app.settings.navigation.about())).wrap());
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(tr("keys-change")).weak());
                    change = ui.link(tr("settings-title")).clicked();
                });
                ui.add_space(6.0);
                egui::ScrollArea::vertical().max_height((room.height() - 220.0).max(120.0)).show(ui, |ui| {
                    crate::access::scroll_keys(ui);
                    egui::Grid::new("keys").num_columns(2).spacing([24.0, 6.0]).show(ui, |ui| {
                        let wide = (ui.available_width() - 190.0).max(160.0);
                        let mut row = |keys: String, what: String| {
                            ui.label(RichText::new(keys).monospace().color(app.skin.accent_2));
                            ui.scope(|ui| {
                                ui.set_max_width(wide);
                                ui.add(egui::Label::new(what).wrap());
                            });
                            ui.end_row();
                        };
                        for keys in ["keys-zoom", "keys-shift", "keys-alt", "keys-ctrl", "keys-enter", "keys-esc", "keys-tab", "keys-press", "keys-lists", "keys-nudge-shift", "keys-nudge-ctrl", "keys-handles", "keys-alt-orbit"] {
                            row(tr(keys), tr(&format!("{keys}-what")));
                        }
                        for (name, keys) in &list {
                            row(keys.clone(), tr(name).trim_end_matches('…').to_owned());
                        }
                    });
                });
            });
        });
        if change {
            crate::settings::open_at(app, "keys");
        }
    }
}

/// A box to tick, with an edge that is seen when it is empty.
pub fn checkbox<'a>(ui: &mut Ui, on: &'a mut bool, name: impl egui::IntoAtoms<'a>) -> egui::Response {
    ui.scope(|ui| {
        let v = ui.visuals_mut();
        v.widgets.inactive.bg_stroke = v.widgets.hovered.bg_stroke;
        v.widgets.inactive.bg_fill = v.extreme_bg_color;
        ui.add(egui::Checkbox::new(on, name))
    })
    .inner
}

/// The line that folds and unfolds what is under it. Folded, it says after
/// its name what is inside. True when it was pressed.
pub fn fold_line(ui: &mut Ui, open: bool, title: &str, what: &str) -> bool {
    let caret = if open { icon::CARET_DOWN } else { icon::CARET_RIGHT };
    let ink = ui.visuals().weak_text_color();
    let mut job = egui::text::LayoutJob::default();
    let body = egui::TextStyle::Button.resolve(ui.style());
    job.append(&format!("{caret}  {title}"), 0.0, egui::TextFormat::simple(body, ink));
    let what = if open { "" } else { what };
    if !what.is_empty() {
        let small = egui::TextStyle::Small.resolve(ui.style());
        job.append(what, 10.0, egui::TextFormat { valign: egui::Align::Center, ..egui::TextFormat::simple(small, ink) });
    }
    let response = ui.add(egui::Button::new(job).frame(false).truncate());
    let said = if what.is_empty() { title.to_owned() } else { format!("{title}: {what}") };
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, &said));
    let clicked = response.clicked();
    if !what.is_empty() {
        response.on_hover_text(what);
    }
    clicked
}

/// The same for a place that has nowhere to keep whether it is open.
pub fn folded(ui: &mut Ui, key: &str, title: &str, what: &str) -> bool {
    let id = ui.make_persistent_id(key);
    let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    if fold_line(ui, open, title, what) {
        open = !open;
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    open
}

/// Names of what is inside, for the line of a folded section.
pub fn names(keys: &[&str]) -> String {
    keys.iter().map(|k| tr(k)).collect::<Vec<_>>().join(" · ")
}

pub fn primary_button(ui: &mut Ui, skin: &crate::skin::Skin, label: &str) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(label).color(skin.on_accent)).fill(skin.accent))
}

/// A step offered in a panel, as wide as the panel so that it is not taken
/// for a line of text. The main one is gold and taller; the others carry a
/// gold edge, which is enough to read as something to press on any theme.
pub fn step_button(ui: &mut Ui, skin: &crate::skin::Skin, label: &str, main: bool) -> egui::Response {
    let wide = ui.available_width();
    if main {
        ui.add(egui::Button::new(RichText::new(label).color(skin.on_accent).strong()).fill(skin.accent).min_size(egui::vec2(wide, skin.sized(32.0))))
    } else {
        ui.add(egui::Button::new(RichText::new(label).color(skin.text)).fill(skin.elevated).stroke(egui::Stroke::new(1.5, skin.accent)).min_size(egui::vec2(wide, skin.sized(28.0))))
    }
}

/// Messages in the bottom-right corner; they leave on their own.
pub fn toasts(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let now = ctx.input(|i| i.time);
    let mut new = Vec::new();
    for t in &mut app.toasts {
        if t.until == 0.0 {
            t.until = now + if t.kind == ToastKind::Bad { 8.0 } else { 3.5 };
            new.push(t.text.clone());
        }
    }
    // A message is also said, for someone who does not see it come.
    if !new.is_empty() {
        crate::access::say(app, new.join(" "));
    }
    // The terminal has it: nothing needs to cover the views.
    if crate::terminal::in_sight(app, &ctx) {
        app.toasts.clear();
    }
    app.toasts.retain(|t| t.until > now);
    if app.toasts.is_empty() {
        return;
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(250));
    let screen = ctx.content_rect();
    egui::Area::new(egui::Id::unique("toasts"))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::RIGHT_BOTTOM)
        .fixed_pos(screen.right_bottom() - Vec2::new(16.0, 44.0))
        .show(&ctx, |ui| {
            for t in &app.toasts {
                let (glyph, color) = match t.kind {
                    ToastKind::Info => (icon::INFO, app.skin.accent_2),
                    ToastKind::Good => (icon::CHECK_CIRCLE, app.skin.success),
                    ToastKind::Bad => (icon::WARNING, app.skin.danger),
                };
                egui::Frame::new()
                    .fill(app.skin.elevated)
                    .stroke(egui::Stroke::new(1.0, faded(color, 0.6)))
                    .corner_radius(app.skin.panel_radius)
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .shadow(app.skin.cast(Depth::Float))
                    .show(ui, |ui| {
                        ui.set_max_width(380.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(glyph).color(color).size(app.skin.sized(16.0)));
                            ui.label(&t.text);
                        });
                    });
                ui.add_space(6.0);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_options_bar_holds_only_what_the_tool_in_hand_can_use() {
        let (mut app, _) = crate::command::tests::app("options");
        // At first start, with the Select tool: nothing to grey out.
        assert_eq!(options_now(&app), []);
        app.set_tool(Tool::Box);
        app.settings.params.wall = 0.0;
        assert_eq!(options_now(&app), [Opt::Side(0), Opt::Side(1), Opt::Side(2), Opt::Line, Opt::Wall]);
        // What belongs to a hollow shape comes with the wall.
        app.settings.params.wall = 2.0;
        assert!(options_now(&app).ends_with(&[Opt::Wall, Opt::OpenTop, Opt::Infill]));
        app.set_tool(Tool::Sphere);
        assert!(!options_now(&app).contains(&Opt::Height));
        app.set_tool(Tool::Measure);
        assert_eq!(options_now(&app), []);
        // While a shape is pulled up: its live sizes, and the way out.
        app.set_tool(Tool::Box);
        app.draft = Draft::Pull { profile: Profile::rect(40.0, 30.0), origin: Default::default(), height: 20.0, wall: 0.0, anchor: egui::Pos2::ZERO, height_locked: false, kind: Tool::Box };
        let live = options_now(&app);
        assert!(matches!(live[0], Opt::Live(_)));
        assert!(live.ends_with(&[Opt::Corner, Opt::Line, Opt::Done, Opt::Cancel]));
    }

    #[test]
    fn what_does_not_fit_in_a_bar_goes_behind_the_button() {
        // Everything fits: no button, so its room is not taken off.
        assert_eq!(fit(&[100.0, 100.0, 100.0], 312.0, 6.0, 34.0), 3);
        // One too many: the button needs room too.
        assert_eq!(fit(&[100.0, 100.0, 100.0], 300.0, 6.0, 34.0), 2);
        assert_eq!(fit(&[100.0, 100.0, 100.0], 245.0, 6.0, 34.0), 1);
        assert_eq!(fit(&[100.0, 100.0, 100.0], 120.0, 6.0, 34.0), 0);
        assert_eq!(fit(&[], 0.0, 6.0, 34.0), 0);
    }

    /// The things of the options bar that a bar of this width shows, of how many.
    fn shown_in(app: &mut App, ctx: &egui::Context, width: f32, zoom: f32) -> (usize, usize) {
        let mut counts = (0, 0);
        ctx.set_zoom_factor(zoom);
        for _ in 0..2 {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(width, 600.0) / zoom)), ..Default::default() };
            ctx.run_ui(input, |ui| {
                egui::Panel::top("bar").exact_size(44.0).show(ui, |ui| {
                    ui.horizontal_centered(|ui| {
                        options_head(app, ui);
                        let list = options_now(app);
                        let sizes: Vec<f32> = list.iter().enumerate().map(|(n, opt)| measure(app, ui, n, *opt, None).x).collect();
                        let gap = ui.spacing().item_spacing.x;
                        counts = (fit(&sizes, ui.available_width(), gap, SMALL + gap), list.len());
                    });
                });
                egui::Panel::top("real").exact_size(44.0).show(ui, |ui| options_bar(app, ui));
                egui::Panel::left("side").exact_size(160.0).show(ui, |ui| options_column(app, ui));
            })
            .textures_delta
            .clear();
        }
        ctx.set_zoom_factor(1.0);
        counts
    }

    #[test]
    fn the_options_bar_is_never_cut_off_in_a_small_window_or_with_large_text() {
        // The language is shared by all tests, so this one stays in English;
        // Russian is looked at in pictures.
        let (mut app, ctx) = crate::command::tests::app("options-fit");
        for tool in [Tool::Select, Tool::Box, Tool::Cone, Tool::Ellipsoid, Tool::Text, Tool::Wall, Tool::Circle] {
            app.set_tool(tool);
            app.settings.params.wall = 2.0;
            let (shown, all) = shown_in(&mut app, &ctx, 2400.0, 1.0);
            assert_eq!(shown, all, "{tool:?} in a wide window");
            let (small, _) = shown_in(&mut app, &ctx, 960.0, 1.0);
            let (large, _) = shown_in(&mut app, &ctx, 960.0, 1.5);
            assert!(large <= small && small <= all, "{tool:?}: {large} {small} {all}");
            if tool == Tool::Text {
                assert!(large < small && small < all, "the text options do not fit and must be behind the button: {large} {small} {all}");
            }
        }
    }

    #[test]
    fn tabs_get_narrower_before_any_is_left_out() {
        let wanted = [110.0, 220.0, 150.0];
        // Room for all.
        assert_eq!(plan_tabs(&wanted, 0, 600.0, 72.0, 2.0, 30.0), TabPlan { shown: vec![(0, 110.0), (1, 220.0), (2, 150.0)], list: false });
        // Narrower, all still there.
        let tight = plan_tabs(&wanted, 0, 400.0, 72.0, 2.0, 30.0);
        assert!(!tight.list && tight.shown.len() == 3);
        assert!(tight.shown.iter().map(|t| t.1).sum::<f32>() <= 400.0 - 4.0);
        assert!(tight.shown.iter().all(|t| t.1 >= 72.0));
        // Too many: a list, and the one in front is among those shown.
        let many = [150.0; 9];
        let plan = plan_tabs(&many, 7, 400.0, 72.0, 2.0, 30.0);
        assert!(plan.list);
        assert!(plan.shown.iter().any(|t| t.0 == 7));
        assert!(plan.shown.len() < 9 && !plan.shown.is_empty());
        let used: f32 = plan.shown.iter().map(|t| t.1 + 2.0).sum();
        assert!(used + 30.0 <= 400.0 + 0.5, "{used}");
        // Hardly any room: still the one in front.
        assert_eq!(plan_tabs(&many, 4, 60.0, 72.0, 2.0, 30.0).shown.iter().map(|t| t.0).collect::<Vec<_>>(), [4]);
    }

    #[test]
    fn a_short_status_bar_drops_the_pointer_place_first_then_the_words() {
        assert_eq!(status_fit(600.0, 300.0, 200.0), (true, true));
        assert_eq!(status_fit(400.0, 300.0, 200.0), (false, true));
        assert_eq!(status_fit(150.0, 300.0, 200.0), (false, false));
        assert_eq!(status_fit(150.0, 0.0, 0.0), (true, true));
    }

    #[test]
    fn the_strips_are_drawn_in_a_small_window_with_many_projects() {
        let (mut app, ctx) = crate::command::tests::app("strips");
        for _ in 0..8 {
            app.new_tab(Default::default(), None);
        }
        for (width, zoom) in [(1440.0, 1.0), (960.0, 1.0), (960.0, 1.5), (960.0, 2.0)] {
            ctx.set_zoom_factor(zoom);
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(width, 600.0) / zoom)), ..Default::default() };
            ctx.run_ui(input, |ui| {
                egui::Panel::top("tabs").exact_size(34.0).show(ui, |ui| tab_strip(&mut app, ui));
                egui::Panel::bottom("status").exact_size(28.0).show(ui, |ui| status_bar(&mut app, ui));
            })
            .textures_delta
            .clear();
        }
        ctx.set_zoom_factor(1.0);
        assert_eq!(app.tabs.len(), 9);
    }
}
