//! The movable pieces of the window: the two toolbars and the three panels.
//!
//! Each piece has a place: docked to a side of the window, floating over
//! the views, in a window of its own that can leave the app's window, or
//! hidden. A docked piece can be folded down to its handle.

use eframe::egui::{self, Align, RichText, Ui, Vec2};
use egui_phosphor::regular as icon;
use serde::{Deserialize, Serialize};

use crate::app::App;
use crate::i18n::tr;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Place {
    Left,
    Right,
    Top,
    Bottom,
    /// A small window over the views, inside the app's window.
    Float,
    /// A window of its own, which can go to another screen.
    Window,
    Hidden,
}

impl Place {
    /// Everywhere a piece can be, apart from hidden.
    pub const SHOWN: [Place; 6] = [Place::Left, Place::Right, Place::Top, Place::Bottom, Place::Float, Place::Window];

    pub fn docked(self) -> bool {
        matches!(self, Place::Left | Place::Right | Place::Top | Place::Bottom)
    }

    pub fn key(self) -> &'static str {
        match self {
            Place::Left => "dock-left",
            Place::Right => "dock-right",
            Place::Top => "dock-top",
            Place::Bottom => "dock-bottom",
            Place::Float => "dock-float",
            Place::Window => "dock-window",
            Place::Hidden => "dock-hide",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Module {
    Tools,
    Options,
    Parts,
    Properties,
    Motion,
    Print,
    /// What is being set up. It is there only while a form is open.
    Form,
}

/// In the order they stand in a side panel: what was asked for comes first.
pub const MODULES: [Module; 7] = [Module::Tools, Module::Options, Module::Form, Module::Print, Module::Parts, Module::Properties, Module::Motion];

impl Module {
    pub fn title(self) -> String {
        tr(self.key())
    }

    pub fn key(self) -> &'static str {
        match self {
            Module::Tools => "dock-tools",
            Module::Options => "dock-options",
            Module::Parts => "panel-parts",
            Module::Properties => "panel-properties",
            Module::Motion => "panel-motion",
            Module::Print => "panel-print",
            Module::Form => "panel-form",
        }
    }

    /// Toolbars are thin strips; the others are panels with a heading.
    fn is_bar(self) -> bool {
        matches!(self, Module::Tools | Module::Options)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Slot {
    pub place: Place,
    /// The side it was last docked to, where closing a window returns it.
    pub home: Place,
    pub collapsed: bool,
}

impl Slot {
    const fn at(place: Place) -> Slot {
        Slot { place, home: place, collapsed: false }
    }
}

/// Where every piece is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layout {
    #[serde(deserialize_with = "read_slots")]
    pub slots: [Slot; 7],
}

/// Settings from before a piece existed have fewer places: the new ones
/// start where they usually are.
fn read_slots<'de, D: serde::Deserializer<'de>>(from: D) -> Result<[Slot; 7], D::Error> {
    let mut slots = Layout::default().slots;
    for (slot, saved) in slots.iter_mut().zip(Vec::<Slot>::deserialize(from)?) {
        *slot = saved;
    }
    Ok(slots)
}

impl Default for Layout {
    fn default() -> Self {
        Layout { slots: [Slot::at(Place::Left), Slot::at(Place::Top), Slot::at(Place::Right), Slot::at(Place::Right), Slot::at(Place::Right), Slot { place: Place::Hidden, home: Place::Right, collapsed: false }, Slot::at(Place::Right)] }
    }
}

impl Layout {
    /// The arrangement older settings describe: panels in the side panel
    /// or floating.
    pub fn from_floats(parts: bool, properties: bool, motion: bool) -> Layout {
        let mut layout = Layout::default();
        for (module, floating) in [(Module::Parts, parts), (Module::Properties, properties), (Module::Motion, motion)] {
            if floating {
                layout.slots[module as usize].place = Place::Float;
            }
        }
        layout
    }

    pub fn slot(&self, module: Module) -> Slot {
        self.slots[module as usize]
    }

    pub fn put(&mut self, module: Module, place: Place) {
        // A form that is not wanted is closed; its place is kept.
        if module == Module::Form && place == Place::Hidden {
            return;
        }
        let slot = &mut self.slots[module as usize];
        slot.place = place;
        if place.docked() {
            slot.home = place;
        }
    }

    /// Back to the side it was last docked to.
    pub fn send_home(&mut self, module: Module) {
        let slot = &mut self.slots[module as usize];
        slot.place = if slot.home.docked() { slot.home } else { Layout::default().slots[module as usize].place };
    }

    pub fn toggle_fold(&mut self, module: Module) {
        let slot = &mut self.slots[module as usize];
        slot.collapsed = !slot.collapsed;
    }
}

/// How a piece lays out what is in it.
#[derive(Clone, Copy, PartialEq)]
enum Flow {
    /// One row, in a bar along the top or bottom.
    Row,
    /// One column, in a bar down a side.
    Column,
    /// Whatever fits: a panel, a floating window, a window of its own.
    Free,
}

fn body(app: &mut App, ui: &mut Ui, module: Module, flow: Flow) {
    match (module, flow) {
        (Module::Tools, Flow::Column) => crate::ui::toolbar(app, ui),
        (Module::Tools, Flow::Row) => drop(ui.horizontal_centered(|ui| crate::ui::toolbar(app, ui))),
        (Module::Tools, Flow::Free) => drop(ui.horizontal_wrapped(|ui| crate::ui::toolbar(app, ui))),
        (Module::Options, Flow::Row) => crate::ui::options_bar(app, ui),
        (Module::Options, _) => drop(ui.horizontal_wrapped(|ui| crate::ui::options_items(app, ui))),
        (Module::Parts, _) => crate::panels::parts(app, ui),
        (Module::Properties, _) => crate::panels::properties(app, ui),
        (Module::Motion, _) => crate::panels::motion(app, ui),
        (Module::Print, _) => crate::print::panel(app, ui),
        (Module::Form, _) => crate::forms::panel(app, ui),
    }
}

/// The choices for one piece: where it goes, folded or not.
fn place_menu(app: &mut App, ui: &mut Ui, module: Module) {
    ui.set_min_width(190.0);
    let slot = app.settings.dock.slot(module);
    ui.label(RichText::new(module.title()).small().color(app.skin.muted));
    let glyphs = [
        (Place::Left, icon::ARROW_LINE_LEFT),
        (Place::Right, icon::ARROW_LINE_RIGHT),
        (Place::Top, icon::ARROW_LINE_UP),
        (Place::Bottom, icon::ARROW_LINE_DOWN),
        (Place::Float, icon::PICTURE_IN_PICTURE),
        (Place::Window, icon::ARROW_SQUARE_OUT),
    ];
    for (place, glyph) in glyphs {
        if ui.selectable_label(slot.place == place, format!("{glyph}   {}", tr(place.key()))).clicked() {
            app.settings.dock.put(module, place);
            ui.close();
        }
    }
    ui.separator();
    if slot.place.docked() {
        let (glyph, key) = if slot.collapsed { (icon::CARET_DOWN, "dock-unfold") } else { (icon::CARET_UP, "dock-fold") };
        if ui.button(format!("{glyph}   {}", tr(key))).clicked() {
            app.settings.dock.toggle_fold(module);
            ui.close();
        }
    }
    if ui.button(format!("{}   {}", icon::EYE_SLASH, tr("dock-hide"))).clicked() {
        hide(app, module);
        ui.close();
    }
}

fn hide(app: &mut App, module: Module) {
    if module == Module::Form {
        crate::forms::close(app);
    }
    app.settings.dock.put(module, Place::Hidden);
}

/// Whether a piece has anything to show now.
fn there(app: &App, module: Module) -> bool {
    module != Module::Form || app.form.is_some()
}

/// The handle of a piece: a small button that opens its menu.
fn grip(app: &mut App, ui: &mut Ui, module: Module) {
    let text = RichText::new(icon::DOTS_SIX_VERTICAL).color(app.skin.muted);
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = Vec2::new(1.0, 2.0);
        ui.visuals_mut().widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
        ui.visuals_mut().widgets.inactive.bg_stroke = egui::Stroke::NONE;
        ui.menu_button(text, |ui| place_menu(app, ui, module)).response.on_hover_text(format!("{}: {}", module.title(), tr("dock-grip-hint")));
    });
}

fn panel(side: Place, id: egui::Id) -> egui::Panel {
    match side {
        Place::Left => egui::Panel::left(id),
        Place::Right => egui::Panel::right(id),
        Place::Top => egui::Panel::top(id),
        _ => egui::Panel::bottom(id),
    }
}

/// The toolbars docked to one side of the window.
pub fn bars(app: &mut App, ui: &mut Ui, side: Place) {
    let across = matches!(side, Place::Top | Place::Bottom);
    for module in [Module::Options, Module::Tools] {
        let slot = app.settings.dock.slot(module);
        if slot.place != side {
            continue;
        }
        let skin = app.skin.clone();
        let id = egui::Id::unique(("dock-bar", module as u8, side as u8, slot.collapsed));
        let fill = if module == Module::Options { skin.elevated } else { skin.panel };
        let frame = egui::Frame::new().fill(fill).stroke(if module == Module::Options { skin.outline() } else { egui::Stroke::NONE });
        let mut area = panel(side, id).show_separator_line(false);
        area = match (slot.collapsed, module, across) {
            (true, _, _) => area.frame(frame.inner_margin(egui::Margin::same(1))).exact_size(20.0).resizable(false),
            (_, Module::Tools, false) => area.frame(frame.inner_margin(egui::Margin::symmetric(4, 0))).exact_size(crate::ui::tool_size(app).x + 8.0).resizable(false),
            (_, Module::Tools, true) => area.frame(frame.inner_margin(egui::Margin::symmetric(6, 2))).exact_size(crate::ui::tool_size(app).y + 8.0).resizable(false),
            (_, Module::Options, true) => area.frame(frame.inner_margin(egui::Margin::symmetric(6, 0))).exact_size(44.0).resizable(false),
            _ => area.frame(frame.inner_margin(egui::Margin::same(8))).default_size(240.0).size_range(160.0..=520.0).resizable(true),
        };
        area.show(ui, |ui| {
            if across {
                ui.horizontal_centered(|ui| {
                    grip(app, ui, module);
                    if !slot.collapsed {
                        body(app, ui, module, Flow::Row);
                    }
                });
            } else {
                ui.vertical_centered(|ui| grip(app, ui, module));
                if !slot.collapsed {
                    let flow = if module == Module::Tools { Flow::Column } else { Flow::Free };
                    egui::ScrollArea::vertical().show(ui, |ui| body(app, ui, module, flow));
                }
            }
        });
    }
}

/// The heading of a panel: its name, the fold arrow and the handle.
fn heading(app: &mut App, ui: &mut Ui, module: Module, foldable: bool) {
    ui.horizontal(|ui| {
        let collapsed = app.settings.dock.slot(module).collapsed;
        if foldable {
            let arrow = if collapsed { icon::CARET_RIGHT } else { icon::CARET_DOWN };
            if ui.add(egui::Button::new(RichText::new(arrow).color(app.skin.muted)).frame(false)).on_hover_text(tr(if collapsed { "dock-unfold" } else { "dock-fold" })).clicked() {
                app.settings.dock.toggle_fold(module);
            }
        }
        let title = if module == Module::Form { crate::forms::title(app) } else { module.title() };
        ui.label(RichText::new(title.to_uppercase()).small().color(app.skin.muted).strong());
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            if module == Module::Form {
                crate::forms::close_button(app, ui);
            }
            grip(app, ui, module);
            let section = if module == Module::Form { crate::forms::help_section(app) } else { crate::manual::for_panel(module) };
            crate::ui::help_button(ui, section);
        });
    });
}

fn card(app: &mut App, ui: &mut Ui, module: Module) {
    // A form that has just opened is brought into sight, its name first.
    let fresh = module == Module::Form && app.form.as_mut().is_some_and(|f| std::mem::take(&mut f.fresh));
    let shown = app.skin.card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        heading(app, ui, module, true);
        if !app.settings.dock.slot(module).collapsed {
            ui.add_space(2.0);
            body(app, ui, module, Flow::Free);
        }
    });
    if fresh {
        shown.response.scroll_to_me(Some(Align::Min));
    }
}

/// The panels docked to one side of the window, sharing one strip that
/// can be made wider or narrower.
pub fn cards(app: &mut App, ui: &mut Ui, side: Place) {
    if !app.settings.show_right_panel {
        return;
    }
    let list: Vec<Module> = MODULES.into_iter().filter(|m| !m.is_bar() && there(app, *m) && app.settings.dock.slot(*m).place == side).collect();
    if list.is_empty() {
        return;
    }
    let across = matches!(side, Place::Top | Place::Bottom);
    let frame = egui::Frame::new().fill(app.skin.panel).inner_margin(egui::Margin::same(8));
    let area = panel(side, egui::Id::unique(("dock-cards", side as u8))).frame(frame).resizable(true);
    let area = if across { area.default_size(250.0).size_range(90.0..=640.0) } else { area.default_size(340.0).size_range(240.0..=640.0) };
    area.show(ui, |ui| {
        if across {
            // Side by side, each scrolling on its own.
            ui.columns(list.len(), |columns| {
                for (column, module) in columns.iter_mut().zip(&list) {
                    egui::ScrollArea::vertical().id_salt(*module as u8).auto_shrink(false).show(column, |ui| card(app, ui, *module));
                }
            });
        } else {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                for module in &list {
                    card(app, ui, *module);
                    ui.add_space(2.0);
                }
            });
        }
    });
}

/// The pieces that float over the views or have a window of their own.
pub fn detached(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    for module in MODULES {
        if !there(app, module) {
            continue;
        }
        match app.settings.dock.slot(module).place {
            Place::Float => {
                let mut open = true;
                let width = if module == Module::Tools { 210.0 } else { 300.0 };
                egui::Window::new(module.title())
                    .id(egui::Id::unique(("dock-float", module as u8)))
                    .frame(app.skin.window().inner_margin(egui::Margin::symmetric(12, 10)))
                    .default_width(width)
                    // Clear of the menus and of each other.
                    .default_pos(ctx.content_rect().left_top() + Vec2::new(380.0 + 36.0 * module as u8 as f32, 150.0 + 36.0 * module as u8 as f32))
                    .resizable(true)
                    .collapsible(true)
                    .open(&mut open)
                    .show(&ctx, |ui| {
                        ui.with_layout(egui::Layout::right_to_left(Align::Min), |ui| grip(app, ui, module));
                        egui::ScrollArea::vertical().max_height(560.0).show(ui, |ui| body(app, ui, module, Flow::Free));
                    });
                if !open && module == Module::Form {
                    crate::forms::close(app);
                } else if !open {
                    // Closing a floating window puts the piece back where it was docked.
                    app.settings.dock.send_home(module);
                }
            }
            Place::Window => {
                let size = match module {
                    Module::Tools => [260.0, 220.0],
                    Module::Options => [760.0, 110.0],
                    _ => [360.0, 560.0],
                };
                let builder = egui::ViewportBuilder::default().with_title(format!("{} · Mechwright Studio", module.title())).with_inner_size(size).with_min_inner_size([160.0, 80.0]);
                let fill = app.skin.panel;
                let closed = ctx.show_viewport_immediate(egui::ViewportId::from_hash_of(("dock-window", module as u8)), builder, |ui, _| {
                    egui::Frame::new().fill(fill).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                        ui.set_min_size(ui.available_size());
                        ui.with_layout(egui::Layout::right_to_left(Align::Min), |ui| grip(app, ui, module));
                        egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| body(app, ui, module, Flow::Free));
                    });
                    ui.ctx().input(|i| i.viewport().close_requested())
                });
                if closed && module == Module::Form {
                    crate::forms::close(app);
                } else if closed {
                    app.settings.dock.send_home(module);
                }
            }
            _ => {}
        }
    }
}

/// The Window menu's entries: one submenu for each piece, and a way back
/// to the usual arrangement.
pub fn window_menu(app: &mut App, ui: &mut Ui) {
    for module in MODULES {
        let place = app.settings.dock.slot(module).place;
        // A form comes and goes with what is being set up.
        if module == Module::Form {
            continue;
        }
        let mark = if place == Place::Hidden { icon::EYE_SLASH } else { icon::CHECK };
        ui.menu_button(format!("{mark}   {}", module.title()), |ui| {
            if place == Place::Hidden && ui.button(format!("{}   {}", icon::EYE, tr("dock-show"))).clicked() {
                app.settings.dock.send_home(module);
                ui.close();
            }
            place_menu(app, ui, module);
        });
    }
}

/// Every piece and every view back where it is at first.
pub fn usual_arrangement(app: &mut App) {
    app.settings.dock = Layout::default();
    app.settings.show_right_panel = true;
    app.settings.views_out = [false; 4];
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_window_goes_back_to_its_side() {
        let mut layout = Layout::default();
        layout.put(Module::Parts, Place::Left);
        layout.put(Module::Parts, Place::Window);
        assert_eq!(layout.slot(Module::Parts).place, Place::Window);
        layout.send_home(Module::Parts);
        assert_eq!(layout.slot(Module::Parts).place, Place::Left);
        // Something hidden from the start returns to its usual side.
        layout.put(Module::Tools, Place::Hidden);
        layout.send_home(Module::Tools);
        assert_eq!(layout.slot(Module::Tools).place, Place::Left);
    }

    #[test]
    fn settings_from_before_the_print_panel_are_kept() {
        let mut old = Layout::default();
        old.put(Module::Parts, Place::Left);
        let mut saved = serde_json::to_value(old).unwrap();
        saved["slots"].as_array_mut().unwrap().truncate(5);
        let read: Layout = serde_json::from_value(saved).unwrap();
        assert_eq!(read, old);
        assert_eq!(read.slot(Module::Print).place, Place::Hidden);
    }

    #[test]
    fn old_settings_keep_their_floating_panels() {
        let layout = Layout::from_floats(false, true, false);
        assert_eq!(layout.slot(Module::Properties).place, Place::Float);
        assert_eq!(layout.slot(Module::Parts).place, Place::Right);
        let text = serde_json::to_string(&layout).unwrap();
        assert_eq!(serde_json::from_str::<Layout>(&text).unwrap(), layout);
    }
}
