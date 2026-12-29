//! The window around the views: menus, the tool options bar, the toolbar,
//! the status bar, dialogs and messages.

use eframe::egui::{self, Align, Key, KeyboardShortcut, Layout, Modifiers, RichText, Ui, Vec2};
use egui_phosphor::regular as icon;
use gp_kernel::gears::{GearKind, GearSpec};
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
    ui.add(egui::DragValue::new(value).speed(0.1).range(0.0..=100_000.0).max_decimals(3).suffix(" mm"))
}

pub fn labelled_mm(ui: &mut Ui, label: &str, value: &mut f64) -> egui::Response {
    ui.label(RichText::new(label).weak());
    mm(ui, value)
}

fn shortcut_text(ui: &Ui, mods: Modifiers, key: Key) -> String {
    crate::command::key_text(ui.ctx(), mods, key)
}

/// A legal line, the same in every language.
const COPYRIGHT: &str = "© 2026 Geekatplay Studio. MIT License.";

/// Keyboard shortcuts. Ignored while a text field has the keyboard.
pub fn shortcuts(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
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
    let edits_text = ctx.egui_wants_keyboard_input() || app.command.open || app.command.form.is_some();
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
    const ALWAYS: [&str; 13] = [
        "file-save-as", "file-save", "file-new", "file-open", "file-quit", "file-close-tab", "file-send-meshwright", "file-export-again", "file-export", "file-print", "help-commands", "settings-title", "help-manual",
    ];
    // Copy, cut and paste come below, Delete has more than one meaning.
    const APART: [&str; 4] = ["edit-copy", "edit-cut", "edit-paste", "edit-delete"];
    let mut delete = false;
    for (name, mods, key) in crate::command::keys(app) {
        if edits_text && (!ALWAYS.contains(&name) || !(mods.command || mods.alt)) || APART[..3].contains(&name) {
            continue;
        }
        // In Edit mode the numbers choose points, edges and faces.
        if app.mode == Mode::Edit && name.starts_with("look-") && mods.is_none() {
            continue;
        }
        if !hit(mods, key) {
            continue;
        }
        match name {
            "edit-delete" => delete = true,
            "file-print" => crate::print::toggle(app),
            _ => crate::command::run(app, &ctx, name),
        }
    }
    // The search and the command form have the keyboard to themselves.
    if edits_text {
        return;
    }
    if hit(CMD_SHIFT, Key::Z) {
        app.redo();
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
    if delete || plain(Key::Backspace) {
        match &mut app.draft {
            Draft::Points { pts, .. } if !pts.is_empty() => {
                pts.pop();
            }
            Draft::None => app.delete_selection(),
            _ => {}
        }
    }
    if plain(Key::Tab) {
        app.toggle_mode();
    }
    if app.mode == Mode::Edit {
        crate::edit::keys(app, ui);
    }
    if plain(Key::Escape) {
        if app.pie.is_some() || app.flyout.is_some() {
            app.pie = None;
            app.flyout = None;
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
        } else {
            app.selection.clear();
            app.marks.clear();
        }
    }
    if plain(Key::Enter) {
        match app.draft {
            Draft::Pull { .. } => app.commit_draft(),
            Draft::Points { .. } => {
                let (index, at) = (app.active_view, ctx.pointer_hover_pos().unwrap_or_default());
                let cam = app.views[index];
                crate::viewport::finish_points(app, at, &cam, app.view_rects[index]);
            }
            Draft::None if app.form.is_some() => crate::forms::apply(app),
            _ => {}
        }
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
    Family { id: "draw", name: "tools-draw", tools: &[Tool::Wall, Tool::Rect, Tool::Circle, Tool::Polygon] },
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
                    ui.set_width(208.0);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    add(ui);
                });
        });
    ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !area.response.rect.contains(p) && !button.contains(p)))
        || ui.input(|i| i.key_pressed(Key::Escape))
}

/// One row of a flyout: icon, name and shortcut.
fn flyout_row(ui: &mut Ui, skin: &crate::skin::Skin, glyph: &str, label: &str, shortcut: &str, active: bool, why: Option<String>) -> bool {
    let enabled = why.is_none();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), if enabled { egui::Sense::click() } else { egui::Sense::hover() });
    let painter = ui.painter();
    if active {
        painter.rect_filled(rect, skin.radius, skin.tint());
    } else if response.hovered() && enabled {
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
    let response = tool_button(app, ui, info.icon, &tr(family.name), active);
    if many {
        more_mark(ui, &skin, response.rect);
    }
    let open = app.flyout == Some(family.id);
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
    let response = if open { response } else { response.on_hover_text(tr("family-combine")) };
    if response.clicked() || response.secondary_clicked() {
        app.flyout = if open { None } else { Some("combine") };
    }
    if app.flyout == Some("combine") {
        let mut act: Option<Option<BoolOp>> = None;
        let cmd = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" };
        let close = flyout(ui, &skin, "combine", response.rect, |ui| {
            if flyout_row(ui, &skin, icon::UNITE, &tr("bool-union"), &format!("{cmd}U"), false, why_not(app, "bool-union")) {
                act = Some(Some(BoolOp::Add));
            }
            if flyout_row(ui, &skin, icon::SUBTRACT, &tr("bool-subtract"), &format!("{cmd}{}X", if cfg!(target_os = "macos") { "⇧" } else { "Shift+" }), false, why_not(app, "bool-subtract")) {
                act = Some(Some(BoolOp::Subtract));
            }
            if flyout_row(ui, &skin, icon::INTERSECT, &tr("bool-intersect"), &format!("{cmd}I"), false, why_not(app, "bool-intersect")) {
                act = Some(Some(BoolOp::Intersect));
            }
            if flyout_row(ui, &skin, icon::EXCLUDE, &tr("bool-separate"), "", false, why_not(app, "bool-separate")) {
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

/// The strip of open projects above the views, with the command search at
/// its right end.
pub fn tab_strip(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let skin = app.skin.clone();
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let mut go = None;
        let mut close = None;
        for i in 0..app.tabs.len() {
            let active = i == app.active_tab;
            let title = app.tab_title(i);
            let dirty = app.tab_dirty(i);
            let galley = ui.painter().layout_no_wrap(title.clone(), skin.font(13.0), skin.text);
            let width = (galley.size().x + 58.0).clamp(110.0, 220.0);
            let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 29.0), egui::Sense::click());
            let painter = ui.painter_at(rect);
            if active {
                painter.rect_filled(rect, egui::CornerRadius { nw: 6, ne: 6, sw: 0, se: 0 }, skin.background);
                painter.hline(rect.x_range(), rect.top() + 1.0, egui::Stroke::new(2.0, skin.accent));
            } else if response.hovered() {
                painter.rect_filled(rect, 6.0, skin.hover);
            }
            let ink = if active { skin.text } else { skin.muted };
            let mut x = rect.left() + 12.0;
            if dirty {
                painter.circle_filled(egui::pos2(x + 3.0, rect.center().y), 3.5, skin.accent);
                x += 12.0;
            }
            painter.text(egui::pos2(x, rect.center().y), egui::Align2::LEFT_CENTER, &title, skin.font(13.0), ink);
            let cross = egui::Rect::from_center_size(egui::pos2(rect.right() - 15.0, rect.center().y), Vec2::splat(18.0));
            let over_cross = response.hover_pos().is_some_and(|p| cross.contains(p));
            if over_cross {
                painter.rect_filled(cross, 4.0, skin.hover);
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
            if let Some(path) = app.tab_path(i) {
                response.on_hover_text(path.display().to_string());
            }
        }
        if ui.add(egui::Button::new(RichText::new(icon::PLUS).size(app.skin.sized(14.0))).frame(false)).on_hover_text(tr("tab-new")).clicked() {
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
            let text = RichText::new(format!("{}   {}", icon::MAGNIFYING_GLASS, tr("find-command"))).color(skin.muted);
            let mut button = egui::Button::new(text).min_size(Vec2::new(210.0, 24.0));
            if let Some((m, k)) = crate::command::key_of(app, "help-commands") {
                button = button.shortcut_text(shortcut_text(ui, m, k));
            }
            if ui.add(button).on_hover_text(tr("find-command-hint")).clicked() {
                crate::command::toggle(app);
            }
        });
    });
}

/// Object or edit: a two-part switch.
fn mode_switch(app: &mut App, ui: &mut Ui) {
    let skin = app.skin.clone();
    for (mode, key, glyph) in [(Mode::Object, "mode-object", icon::CUBE), (Mode::Edit, "mode-edit", icon::PENCIL_SIMPLE)] {
        let active = app.mode == mode;
        let text = RichText::new(format!("{glyph}  {}", tr(key))).color(if active { skin.accent_2 } else { skin.muted });
        let response = ui.add(egui::Button::new(text).frame(false)).on_hover_text(format!("{}  ({})", tr("mode-hint"), crate::command::key_of(app, "mode-edit").map(|(m, k)| shortcut_text(ui, m, k)).unwrap_or_default()));
        if active {
            let r = response.rect;
            ui.painter().hline(r.x_range(), r.bottom() + 2.0, egui::Stroke::new(2.0, skin.accent));
        }
        if response.clicked() && !active {
            app.toggle_mode();
        }
    }
}

/// The size of a toolbar button: room for an icon over its name.
pub const TOOL_BUTTON: Vec2 = Vec2::new(64.0, 40.0);
/// The same with the names turned off in Settings.
const TOOL_BUTTON_BARE: Vec2 = Vec2::new(40.0, 34.0);

pub fn tool_size(app: &App) -> Vec2 {
    if app.settings.tool_names { TOOL_BUTTON } else { TOOL_BUTTON_BARE }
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
    if !app.settings.tool_names {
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
pub fn help_button(ui: &mut Ui, section: &'static str) {
    let weak = ui.visuals().weak_text_color();
    let response = ui.add(egui::Button::new(RichText::new(icon::QUESTION).color(weak)).frame(false)).on_hover_text(tr("help-here"));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("help-here")));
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

fn fill_controls(app: &mut App, ui: &mut Ui) {
    let p = &mut app.settings.params;
    ui.label(RichText::new(tr("label-wall")).weak());
    ui.add(egui::DragValue::new(&mut p.wall).speed(0.1).range(0.0..=1000.0).max_decimals(2).suffix(" mm"))
        .on_hover_text(tr("hint-wall"));
    if p.wall > 0.0 {
        crate::ui::checkbox(ui, &mut p.open_top, tr("label-open-top"));
        ui.label(RichText::new(tr("label-infill")).weak());
        ui.add(egui::DragValue::new(&mut p.infill).speed(1.0).range(0.0..=100.0).max_decimals(0).suffix(" %"))
            .on_hover_text(tr("hint-infill"));
    }
}

/// Top bar: quick actions, then the options of the tool in use.
pub fn options_bar(app: &mut App, ui: &mut Ui) {
    ui.horizontal_centered(|ui| options_row(app, ui, true));
}

/// The same things for a place that is not one long row: they wrap.
pub fn options_items(app: &mut App, ui: &mut Ui) {
    options_row(app, ui, false);
}

fn options_row(app: &mut App, ui: &mut Ui, one_row: bool) {
    {
        ui.spacing_mut().item_spacing.x = 6.0;
        let large = app.skin.sized(16.0);
        let quick = |ui: &mut Ui, why: Option<String>, glyph: &str, tip: String| {
            ui.add_enabled(why.is_none(), egui::Button::new(RichText::new(glyph).size(large)).frame(false)).on_hover_text(tip).on_disabled_hover_text(why.unwrap_or_default()).clicked()
        };
        if quick(ui, None, icon::FLOPPY_DISK, tr("file-save")) {
            app.save(false);
        }
        if quick(ui, why_not(app, "edit-undo"), icon::ARROW_COUNTER_CLOCKWISE, tr("edit-undo")) {
            app.undo();
        }
        if quick(ui, why_not(app, "edit-redo"), icon::ARROW_CLOCKWISE, tr("edit-redo")) {
            app.redo();
        }
        divider(ui);
        mode_switch(app, ui);
        divider(ui);
        let info = tool_info(app.tool);
        let pill = format!("{}  {}", info.icon, tr(info.key));
        egui::Frame::new().fill(app.skin.tint()).corner_radius(app.skin.radius).inner_margin(egui::Margin::symmetric(10, 4)).show(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(pill).color(app.skin.accent_2)).extend());
        });
        help_button(ui, crate::manual::for_tool(app));
        ui.add_space(4.0);
        if one_row {
            egui::ScrollArea::horizontal().show(ui, |ui| tool_options(app, ui));
        } else {
            tool_options(app, ui);
        }
    }
}

fn tool_options(app: &mut App, ui: &mut Ui) {
    // A shape being pulled up shows its live numbers, which can be typed.
    if let Draft::Pull { height, wall, height_locked, profile, .. } = &mut app.draft {
        if labelled_mm(ui, &tr("label-height"), height).changed() {
            *height_locked = true;
        }
        match profile {
            Profile::Path { width, .. } => {
                labelled_mm(ui, &tr("label-wall"), width);
            }
            Profile::Rect { w, h, radius } => {
                labelled_mm(ui, &tr("label-width"), w);
                labelled_mm(ui, &tr("label-depth"), h);
                labelled_mm(ui, &tr("label-corner"), radius);
                labelled_mm(ui, &tr("label-wall"), wall);
            }
            Profile::Ellipse { rx, ry } => {
                let mut d = *rx * 2.0;
                if labelled_mm(ui, &tr("label-diameter"), &mut d).changed() {
                    *rx = d / 2.0;
                    *ry = d / 2.0;
                }
                labelled_mm(ui, &tr("label-wall"), wall);
            }
            _ => {
                labelled_mm(ui, &tr("label-wall"), wall);
            }
        }
        divider(ui);
        if ui.button(format!("{}  {}", icon::CHECK_CIRCLE, tr("action-done"))).clicked() {
            app.commit_draft();
        }
        if ui.button(tr("action-cancel")).clicked() {
            app.draft = Draft::None;
        }
        return;
    }
    let tool = app.tool;
    match tool {
        Tool::Select | Tool::Lasso if app.mode == Mode::Edit => crate::edit::options(app, ui),
        // What is done to parts is in the Modify menu, the ring and Combine.
        Tool::Select | Tool::Lasso => {}
        Tool::Measure => {
            ui.label(RichText::new(tr("tool-measure-hint")).weak());
            if let [a, b] = app.measure[..] {
                divider(ui);
                ui.label(strong(format!("{:.3} mm", (b - a).length()), app.skin.sized(13.0)));
            }
        }
        Tool::Rect | Tool::Circle | Tool::Polygon => {
            fill_controls(app, ui);
            if tool == Tool::Circle {
                segments(app, ui);
            }
        }
        Tool::Wall => {
            let p = &mut app.settings.params;
            if p.wall <= 0.0 {
                p.wall = 1.2;
            }
            labelled_mm(ui, &tr("label-wall"), &mut p.wall);
            labelled_mm(ui, &tr("label-height"), &mut p.height);
        }
        Tool::Box => {
            let p = &mut app.settings.params;
            labelled_mm(ui, &tr("label-width"), &mut p.size[0]);
            labelled_mm(ui, &tr("label-depth"), &mut p.size[1]);
            labelled_mm(ui, &tr("label-height"), &mut p.size[2]);
            divider(ui);
            fill_controls(app, ui);
        }
        Tool::Cylinder | Tool::Cone | Tool::Pyramid | Tool::Prism | Tool::Sphere => {
            let p = &mut app.settings.params;
            let mut d = p.radius * 2.0;
            if labelled_mm(ui, &tr("label-diameter"), &mut d).changed() {
                p.radius = d / 2.0;
            }
            if tool == Tool::Cone {
                let mut d = p.top_radius * 2.0;
                if labelled_mm(ui, &tr("label-top-diameter"), &mut d).changed() {
                    p.top_radius = d / 2.0;
                }
            }
            if tool != Tool::Sphere {
                labelled_mm(ui, &tr("label-height"), &mut p.height);
            }
            if matches!(tool, Tool::Pyramid | Tool::Prism) {
                ui.label(RichText::new(tr("label-sides")).weak());
                ui.add(egui::DragValue::new(&mut p.sides).range(3..=64));
            } else {
                segments(app, ui);
            }
            divider(ui);
            fill_controls(app, ui);
        }
        Tool::Ellipsoid => {
            let p = &mut app.settings.params;
            for (i, key) in ["label-width", "label-depth", "label-height"].iter().enumerate() {
                let mut d = p.radii[i] * 2.0;
                if labelled_mm(ui, &tr(key), &mut d).changed() {
                    p.radii[i] = d / 2.0;
                }
            }
            segments(app, ui);
            divider(ui);
            fill_controls(app, ui);
        }
        Tool::Text => text_controls(ui, &app.fonts, &mut app.settings.params.text, &mut app.settings.params.font, &mut app.settings.params.text_size, &mut app.settings.params.text_height, &mut app.settings.params.text_style),
    }
}

fn segments(app: &mut App, ui: &mut Ui) {
    ui.label(RichText::new(tr("label-segments")).weak());
    ui.add(egui::DragValue::new(&mut app.settings.params.segments).range(6..=360)).on_hover_text(tr("hint-segments"));
}

pub fn text_controls(ui: &mut Ui, fonts: &crate::fonts::SystemFonts, text: &mut String, font: &mut String, size: &mut f64, height: &mut f64, style: &mut gp_kernel::text::TextStyle) {
    ui.add(egui::TextEdit::singleline(text).desired_width(160.0));
    egui::ComboBox::from_id_salt("font").selected_text(font.clone()).width(150.0).show_ui(ui, |ui| {
        for name in fonts.names() {
            ui.selectable_value(font, name.to_owned(), name);
        }
    });
    labelled_mm(ui, &tr("label-size"), size);
    labelled_mm(ui, &tr("label-text-thickness"), height).on_hover_text(tr("hint-text-thickness"));
    let small = |ui: &mut Ui, key: &str, hint: &str, value: &mut f64, low: f64| {
        ui.label(RichText::new(tr(key)).weak());
        ui.add(egui::DragValue::new(value).speed(0.05).range(low..=20.0).max_decimals(2).suffix(" mm")).on_hover_text(tr(hint));
    };
    small(ui, "label-text-bevel", "hint-text-bevel", &mut style.bevel, 0.0);
    small(ui, "label-text-round", "hint-text-round", &mut style.round, 0.0);
    small(ui, "label-text-weight", "hint-text-weight", &mut style.weight, -5.0);
    ui.label(RichText::new(tr("label-text-bend")).weak());
    ui.horizontal(|ui| {
        for (axis, hint) in ["hint-text-bend-x", "hint-text-bend-y", "hint-text-bend-z"].into_iter().enumerate() {
            ui.add(egui::DragValue::new(&mut style.bend[axis]).speed(1.0).range(-360.0..=360.0).max_decimals(0).prefix(["X ", "Y ", "Z "][axis]).suffix("°")).on_hover_text(tr(hint));
        }
    });
}

/// The one line that says what to do now.
pub fn hint_key(app: &App) -> String {
    use gp_kernel::edit::ElementKind;
    if app.form.as_ref().is_some_and(|f| f.pick.is_some()) {
        return "form-click".into();
    }
    match (&app.draft, app.tool) {
        (Draft::Pull { .. }, _) => "hint-pull".into(),
        (Draft::Points { .. }, _) => "hint-points".into(),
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
        (Draft::Points { .. }, _) | (_, Tool::Wall | Tool::Polygon) => "hint-more-points",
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
        if ui.selectable_label(here, format!("{step} mm")).clicked() {
            app.set_grid(step);
            ui.close();
        }
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("grid-other")).weak());
        let mut step = app.settings.grid_step;
        if ui.add(egui::DragValue::new(&mut step).speed(0.05).range(0.1..=100.0).max_decimals(2).suffix(" mm")).changed() {
            app.set_grid(step);
        }
    });
    ui.separator();
    crate::ui::checkbox(ui, &mut app.settings.snap, tr("view-snap"));
}

pub fn status_bar(app: &mut App, ui: &mut Ui) {
    ui.horizontal_centered(|ui| {
        let skin = app.skin.clone();
        let hint = tr(&hint_key(app));
        // The counts on the right come first; the hint gets what is left
        // and is cut short when a long language does not fit.
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let tris = app.scene.triangle_count();
            ui.label(RichText::new(trf("status-counts", &[&app.doc.parts.len()])).color(skin.muted)).on_hover_text(trf("status-triangles", &[&tris]));
            ui.separator();
            let broken = app.doc.parts.iter().filter(|p| app.scene.built(p.id).is_some_and(|b| !b.report.is_printable())).count();
            if app.doc.parts.is_empty() {
                // Nothing to judge yet.
            } else if broken > 0 {
                ui.label(RichText::new(format!("{}  {}", icon::WARNING, trf("status-broken", &[&broken]))).color(skin.danger));
                ui.separator();
            } else {
                ui.label(RichText::new(format!("{}  {}", icon::CHECK_CIRCLE, tr("status-watertight"))).color(skin.success)).on_hover_text(tr("status-watertight-hint"));
                ui.separator();
            }
            if !app.scene.clashes.is_empty() {
                let volume: f64 = app.scene.clashes.iter().map(|c| c.volume).sum();
                ui.label(RichText::new(format!("{}  {}", icon::WARNING, trf("status-clash", &[&app.scene.clashes.len(), &format!("{volume:.1}")]))).color(skin.danger));
                ui.separator();
            }
            if let Some(c) = app.cursor {
                ui.label(RichText::new(format!("X {:8.2}   Y {:8.2}   Z {:8.2}", c.x, c.y, c.z)).monospace().color(skin.muted));
                ui.separator();
            }
            let grid = if app.settings.snap { trf("grid-step", &[&app.settings.grid_step]) } else { tr("grid-off") };
            let text = RichText::new(format!("{}  {grid}  {}", icon::MAGNET, icon::CARET_UP)).color(if app.settings.snap { skin.accent_2 } else { skin.muted });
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
            ui.set_width(400.0);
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
    if app.show_about {
        egui::Window::new(tr("help-about")).frame(frame).collapsible(false).resizable(false).open(&mut app.show_about).show(&ctx, |ui| {
            ui.label(strong(tr("app-name"), skin.sized(18.0)));
            ui.label(RichText::new(format!("{} {}", tr("about-version"), env!("CARGO_PKG_VERSION"))).weak());
            ui.add_space(6.0);
            ui.label(tr("about-body"));
            ui.label(RichText::new(COPYRIGHT).weak());
        });
    }
    if app.show_tour {
        egui::Window::new(tr("help-tour")).frame(frame).collapsible(false).resizable(false).open(&mut app.show_tour).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(&ctx, |ui| {
            ui.set_max_width(460.0);
            ui.label(strong(tr("tour-title"), skin.sized(16.0)));
            ui.add_space(6.0);
            for (glyph, key) in [(icon::CURSOR, "tour-1"), (icon::CUBE, "tour-2"), (icon::ARROWS_OUT_CARDINAL, "tour-3"), (icon::UNITE, "tour-4"), (icon::MAGNIFYING_GLASS, "tour-5"), (icon::PRINTER, "tour-6")] {
                ui.horizontal_top(|ui| {
                    ui.label(RichText::new(glyph).color(app.skin.accent_2).size(app.skin.sized(16.0)));
                    ui.add(egui::Label::new(tr(key)).wrap());
                });
                ui.add_space(4.0);
            }
            ui.label(RichText::new(tr("tour-again")).weak().small());
        });
    }
    if app.show_shortcuts {
        let mut change = false;
        let list: Vec<(&str, String)> = crate::command::keys(app).into_iter().map(|(name, m, k)| (name, shortcut_text(ui, m, k))).collect();
        egui::Window::new(tr("help-shortcuts")).frame(frame).collapsible(false).resizable(false).open(&mut app.show_shortcuts).show(&ctx, |ui| {
            ui.label(tr(app.settings.navigation.about()));
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("keys-change")).weak());
                change = ui.link(tr("settings-title")).clicked();
            });
            ui.add_space(6.0);
            egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 220.0).max(200.0)).show(ui, |ui| egui::Grid::new("keys").num_columns(2).spacing([24.0, 6.0]).show(ui, |ui| {
                let mut row = |keys: String, what: String| {
                    ui.label(RichText::new(keys).monospace().color(app.skin.accent_2));
                    ui.label(what);
                    ui.end_row();
                };
                for keys in ["keys-zoom", "keys-shift", "keys-alt", "keys-ctrl", "keys-enter", "keys-esc", "keys-tab", "keys-handles", "keys-alt-orbit"] {
                    row(tr(keys), tr(&format!("{keys}-what")));
                }
                for (name, keys) in &list {
                    row(keys.clone(), tr(name).trim_end_matches('…').to_owned());
                }
            }));
        });
        if change {
            crate::settings::open_at(app, "keys");
        }
    }
}

/// The form of a gear or a pair of them.
pub fn gear_form(ui: &mut Ui, skin: &crate::skin::Skin, d: &mut crate::app::GearDialog) {
    gear_fields(ui, &mut d.spec);
    let meshable = d.can_pair();
    ui.add_space(6.0);
    ui.add_enabled_ui(meshable, |ui| checkbox(ui, &mut d.pair, tr("gear-pair"))).inner.on_disabled_hover_text(tr("why-no-pair"));
    if d.pairs() {
        egui::Grid::new("gear_pair").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
            ui.label(tr("gear-mate-teeth"));
            ui.add(egui::DragValue::new(&mut d.mate_teeth).range(4..=400));
            ui.end_row();
            ui.label(tr("gear-ratio"));
            ui.label(strong(format!("1 : {:.3}", f64::from(d.mate_teeth) / f64::from(d.spec.teeth.max(1))), skin.sized(13.0)));
            ui.end_row();
            ui.label(tr("gear-distance"));
            let distance = gp_kernel::gears::mesh_pair(&d.spec, &d.mate()).map(|m| m.center_distance).unwrap_or(0.0);
            ui.label(strong(format!("{distance:.3} mm"), skin.sized(13.0)));
            ui.end_row();
        });
    }
    if d.spec.teeth < d.spec.min_teeth_without_undercut() && meshable {
        ui.add(egui::Label::new(RichText::new(tr("gear-shift-note")).weak().small()).wrap());
    }
}

/// The numbers of a gear, shared by its form and the Properties panel.
pub fn gear_fields(ui: &mut Ui, spec: &mut GearSpec) {
    let kinds: [(&str, GearKind); 6] = [
        ("gear-spur", GearKind::Spur),
        ("gear-helical", GearKind::Helical { helix_deg: 20.0 }),
        ("gear-herringbone", GearKind::Herringbone { helix_deg: 25.0 }),
        ("gear-rack", GearKind::Rack),
        ("gear-worm", GearKind::Worm { diameter_factor: 10.0, length: 30.0 }),
        ("gear-bevel", GearKind::Bevel { mate_teeth: 20 }),
    ];
    let same = |a: &GearKind, b: &GearKind| std::mem::discriminant(a) == std::mem::discriminant(b);
    egui::Grid::new("gear").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
        ui.label(tr("gear-kind"));
        let current = kinds.iter().find(|k| same(&k.1, &spec.kind)).map_or("gear-spur", |k| k.0);
        egui::ComboBox::from_id_salt("gear_kind").selected_text(tr(current)).show_ui(ui, |ui| {
            for (key, kind) in kinds {
                if ui.selectable_label(same(&kind, &spec.kind), tr(key)).clicked() {
                    spec.kind = kind;
                    if matches!(kind, GearKind::Worm { .. }) {
                        spec.teeth = spec.teeth.min(4);
                    } else {
                        spec.teeth = spec.teeth.max(8);
                    }
                }
            }
        });
        ui.end_row();
        ui.label(tr("gear-module")).on_hover_text(tr("gear-module-hint"));
        ui.add(egui::DragValue::new(&mut spec.module).speed(0.05).range(0.3..=50.0).max_decimals(2).suffix(" mm"));
        ui.end_row();
        let worm = matches!(spec.kind, GearKind::Worm { .. });
        ui.label(tr(if worm { "gear-starts" } else { "gear-teeth" }));
        ui.add(egui::DragValue::new(&mut spec.teeth).range(if worm { 1..=8 } else { 4..=400 }));
        ui.end_row();
        match &mut spec.kind {
            GearKind::Helical { helix_deg } | GearKind::Herringbone { helix_deg } => {
                ui.label(tr("gear-helix"));
                ui.add(egui::DragValue::new(helix_deg).speed(0.5).range(-45.0..=45.0).suffix("°"));
                ui.end_row();
            }
            GearKind::Worm { diameter_factor, length } => {
                ui.label(tr("gear-worm-q"));
                ui.add(egui::DragValue::new(diameter_factor).speed(0.1).range(5.0..=20.0));
                ui.end_row();
                ui.label(tr("label-length"));
                mm(ui, length);
                ui.end_row();
            }
            GearKind::Bevel { mate_teeth } => {
                ui.label(tr("gear-mate-teeth"));
                ui.add(egui::DragValue::new(mate_teeth).range(4..=400));
                ui.end_row();
            }
            _ => {}
        }
        ui.label(tr("gear-thickness"));
        mm(ui, &mut spec.thickness);
        ui.end_row();
        ui.label(tr("gear-bore"));
        mm(ui, &mut spec.bore);
        ui.end_row();
    });
    egui::CollapsingHeader::new(tr("form-more")).id_salt("gear-more").show(ui, |ui| egui::Grid::new("gear-fine").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
        ui.label(tr("gear-pressure"));
        ui.add(egui::DragValue::new(&mut spec.pressure_angle_deg).speed(0.5).range(14.5..=30.0).suffix("°"));
        ui.end_row();
        ui.label(tr("gear-backlash")).on_hover_text(tr("gear-backlash-hint"));
        ui.add(egui::DragValue::new(&mut spec.backlash).speed(0.01).range(0.0..=1.0).max_decimals(2).suffix(" mm"));
        ui.end_row();
        ui.label(tr("gear-flank")).on_hover_text(tr("gear-flank-hint"));
        ui.add(egui::DragValue::new(&mut spec.flank_points).range(2..=16));
        ui.end_row();
    }));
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

pub fn primary_button(ui: &mut Ui, skin: &crate::skin::Skin, label: &str) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(label).color(skin.on_accent)).fill(skin.accent))
}

/// Messages in the bottom-right corner; they leave on their own.
pub fn toasts(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let now = ctx.input(|i| i.time);
    for t in &mut app.toasts {
        if t.until == 0.0 {
            t.until = now + if t.kind == ToastKind::Bad { 8.0 } else { 3.5 };
        }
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
