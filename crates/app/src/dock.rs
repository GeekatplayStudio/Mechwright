//! The movable pieces of the window: the two toolbars and the three panels.
//!
//! Each piece has a place: docked to a side of the window, floating over
//! the views, in a window of its own that can leave the app's window, or
//! hidden. A docked piece can be folded down to its handle.
//!
//! Each piece has a handle. Dragging it moves the piece: to a side of the
//! window, or over the views, where it floats. A click on the handle (or
//! Enter, with the keyboard) opens a menu with the same choices.

use eframe::egui::{self, Align, Align2, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};
use egui_phosphor::regular as icon;
use serde::{Deserialize, Serialize};

use crate::app::App;
use crate::i18n::{tr, trf};
use crate::skin::faded;

/// The side of the smallest thing that is clicked: a handle, a fold arrow.
pub const GRIP: f32 = 28.0;

/// How far into the views a side reaches for a piece dragged by its handle.
const REACH: f32 = 44.0;
/// The same for a floating window dragged by its title: only the very
/// edge, so that a window can still be parked near a side.
const REACH_WINDOW: f32 = 10.0;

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
    /// Everything the program has to say.
    Terminal,
    /// What the design is made of. It came last: the settings know the
    /// pieces by their place here.
    Materials,
}

/// In the order they stand in a side panel: what was asked for comes first,
/// then the panel of the step at the top.
pub const MODULES: [Module; COUNT] = [Module::Tools, Module::Options, Module::Form, Module::Print, Module::Materials, Module::Motion, Module::Parts, Module::Properties, Module::Terminal];
const COUNT: usize = 9;
/// The turns as they usually were before there were steps.
const BEFORE_STEPS: [u8; 8] = [0, 1, 4, 5, 6, 3, 2, 7];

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
            Module::Terminal => "panel-terminal",
            Module::Materials => "panel-materials",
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
    pub slots: [Slot; COUNT],
    /// The turn of each piece among those on the same side, lowest first.
    /// Settings from before pieces could be put in order have none.
    #[serde(default = "usual_order", deserialize_with = "read_order")]
    pub order: [u8; COUNT],
}

fn usual_order() -> [u8; COUNT] {
    let mut order = [0; COUNT];
    for (turn, module) in MODULES.iter().enumerate() {
        order[*module as usize] = turn as u8;
    }
    order
}

/// A piece the settings do not know yet comes last.
fn read_order<'de, D: serde::Deserializer<'de>>(from: D) -> Result<[u8; COUNT], D::Error> {
    let mut order = usual_order();
    let saved = Vec::<u8>::deserialize(from)?;
    if saved == BEFORE_STEPS {
        return Ok(order);
    }
    for (turn, saved) in order.iter_mut().zip(saved) {
        *turn = saved;
    }
    Ok(order)
}

/// Settings from before a piece existed have fewer places: the new ones
/// start where they usually are.
fn read_slots<'de, D: serde::Deserializer<'de>>(from: D) -> Result<[Slot; COUNT], D::Error> {
    let mut slots = Layout::default().slots;
    let saved = Vec::<Slot>::deserialize(from)?;
    let before_steps = saved.len() < COUNT;
    for (slot, saved) in slots.iter_mut().zip(saved) {
        *slot = saved;
    }
    // The Print panel was put away when it was not wanted. Now the step says
    // when it is there.
    let print = &mut slots[Module::Print as usize];
    if before_steps && print.place == Place::Hidden {
        print.place = print.home;
    }
    Ok(slots)
}

impl Default for Layout {
    fn default() -> Self {
        Layout { slots: [Slot::at(Place::Left), Slot::at(Place::Top), Slot::at(Place::Right), Slot::at(Place::Right), Slot::at(Place::Right), Slot::at(Place::Right), Slot::at(Place::Right), Slot::at(Place::Bottom), Slot::at(Place::Right)], order: usual_order() }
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

    /// Every piece, in the order they stand in on a side.
    pub fn ordered(&self) -> [Module; COUNT] {
        let mut list = MODULES;
        list.sort_by_key(|m| self.order[*m as usize]);
        list
    }

    /// The panels docked to a side, first to last.
    pub fn panels(&self, side: Place) -> Vec<Module> {
        self.ordered().into_iter().filter(|m| !m.is_bar() && self.slot(*m).place == side).collect()
    }

    /// Dock a piece to a side: in front of `before`, or after the last
    /// panel there. The two bars keep their order.
    pub fn dock(&mut self, module: Module, side: Place, before: Option<Module>) {
        self.put(module, side);
        if module.is_bar() {
            return;
        }
        let mut list: Vec<Module> = self.ordered().into_iter().filter(|m| *m != module).collect();
        let at = match before.and_then(|b| list.iter().position(|m| *m == b)) {
            Some(at) => at,
            None => list.iter().rposition(|m| !m.is_bar() && self.slot(*m).place == side).map_or(list.len(), |last| last + 1),
        };
        list.insert(at, module);
        for (turn, m) in list.iter().enumerate() {
            self.order[*m as usize] = turn as u8;
        }
    }

    /// Let go of a dragged piece.
    pub fn land(&mut self, module: Module, aim: Aim, before: Option<Module>) {
        match aim {
            Aim::Side(side) => self.dock(module, side, before),
            Aim::Float => self.put(module, Place::Float),
            Aim::Stay => {}
        }
    }
}

/// Where a piece that is being dragged would land.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aim {
    /// On a side of the window.
    Side(Place),
    /// Over the views, where it floats.
    Float,
    /// Outside the window: it stays where it was.
    Stay,
}

/// What a point of the window means for a dragged piece. `views` is the
/// middle of the window and `reach` how far into it the sides go.
pub fn aim(at: Option<Pos2>, whole: Rect, views: Rect, reach: f32) -> Aim {
    let Some(at) = at.filter(|p| whole.contains(*p)) else { return Aim::Stay };
    // Small views keep a middle to drop on.
    let reach = reach.min(views.width() / 4.0).min(views.height() / 4.0).max(0.0);
    let middle = views.shrink(reach);
    if middle.contains(at) {
        return Aim::Float;
    }
    // A corner belongs to the side the pointer is deeper in.
    let past = [(middle.left() - at.x, Place::Left), (at.x - middle.right(), Place::Right), (middle.top() - at.y, Place::Top), (at.y - middle.bottom(), Place::Bottom)];
    past.into_iter().max_by(|a, b| a.0.total_cmp(&b.0)).map_or(Aim::Stay, |deepest| Aim::Side(deepest.1))
}

/// The panel a dragged one is put in front of: the first whose middle the
/// pointer has not passed. `None` is after the last.
pub fn before(at: Pos2, across: bool, panels: &[(Module, Rect)]) -> Option<Module> {
    panels.iter().find(|(_, r)| if across { at.x < r.center().x } else { at.y < r.center().y }).map(|p| p.0)
}

/// A piece on its way to another place.
#[derive(Clone, Copy)]
struct Drag {
    module: Module,
    /// A floating window dragged by its title. It moves by itself; only
    /// a side is something new for it.
    window: bool,
}

/// What the pieces know from one frame to the next.
#[derive(Clone, Copy, Default)]
struct Seen {
    /// Where each panel was drawn, this frame and the one before.
    now: [Option<Rect>; COUNT],
    before: [Option<Rect>; COUNT],
    /// The middle of the window, where the views are.
    views: Option<Rect>,
    /// The last thing that pointed was a finger or a pen: nothing hovers.
    touch: bool,
    /// Where a piece that was dropped over the views goes.
    float_at: [Option<Pos2>; COUNT],
}

fn seen(ctx: &egui::Context) -> Seen {
    ctx.data(|d| d.get_temp(egui::Id::unique("dock-seen"))).unwrap_or_default()
}

fn see(ctx: &egui::Context, change: impl FnOnce(&mut Seen)) {
    ctx.data_mut(|d| change(d.get_temp_mut_or_default(egui::Id::unique("dock-seen"))));
}

fn dragged(ctx: &egui::Context) -> Option<Drag> {
    ctx.data(|d| d.get_temp(egui::Id::unique("dock-drag")))
}

fn set_drag(ctx: &egui::Context, drag: Option<Drag>) {
    ctx.data_mut(|d| match drag {
        Some(drag) => drop(d.insert_temp(egui::Id::unique("dock-drag"), drag)),
        None => d.remove::<Drag>(egui::Id::unique("dock-drag")),
    });
}

/// The views say where they are, for pieces dropped on them.
pub fn views_are(ctx: &egui::Context, rect: Rect) {
    see(ctx, |s| s.views = Some(rect));
}

/// Before anything else in a frame: Esc belongs to a piece that is being
/// dragged, and puts it back.
pub fn begin(ctx: &egui::Context) {
    let (touched, moved) = ctx.input(|i| (i.events.iter().any(|e| matches!(e, egui::Event::Touch { .. })), i.events.iter().any(|e| matches!(e, egui::Event::PointerMoved(_)))));
    see(ctx, |s| {
        s.before = std::mem::take(&mut s.now);
        if touched || moved {
            s.touch = touched;
        }
    });
    if dragged(ctx).is_some() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        set_drag(ctx, None);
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
        (Module::Options, Flow::Column) => crate::ui::options_column(app, ui),
        (Module::Options, Flow::Free) => drop(ui.horizontal_wrapped(|ui| crate::ui::options_items(app, ui))),
        (Module::Parts, _) => crate::panels::parts(app, ui),
        // A number half typed when another project comes on screen must not
        // go to a part of that one: its fields are other fields.
        (Module::Properties, _) => {
            ui.push_id(app.tab_uid(), |ui| crate::panels::properties(app, ui));
        }
        (Module::Motion, _) => crate::flow::test(app, ui),
        (Module::Materials, _) => crate::filaments::panel(app, ui),
        (Module::Print, _) => crate::print::panel(app, ui),
        (Module::Form, _) => crate::forms::panel(app, ui),
        (Module::Terminal, _) => crate::terminal::panel(app, ui),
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
            // As when it is dragged to a side: the side must be in sight,
            // and Motion stays where it was put, joints or not.
            if place.docked() && !module.is_bar() && module != Module::Terminal {
                app.settings.show_right_panel = true;
                crate::panels::asked_for(app, module);
            }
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
    if module == Module::Form { app.form.is_some() } else { crate::flow::shows(app, module) }
}

/// The handle of a piece. Dragging it moves the piece; a click, or Enter
/// when it has the keyboard, opens the menu with the same choices. It
/// always takes its room and is drawn only when the piece is pointed at,
/// so nothing shifts when it comes and goes.
fn grip(app: &mut App, ui: &mut Ui, module: Module, near: bool) {
    let ctx = ui.ctx().clone();
    // A piece in a window of its own is moved with that window.
    let own_window = app.settings.dock.slot(module).place == Place::Window;
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(GRIP), Sense::hover());
    let response = ui.interact(rect, grip_id(module), if own_window { Sense::click() } else { Sense::click_and_drag() });
    let name = trf(if own_window { "dock-grip-menu" } else { "dock-grip" }, &[&module.title()]);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
    if response.drag_started() {
        set_drag(&ctx, Some(Drag { module, window: false }));
    }
    let held = dragged(&ctx).is_some_and(|d| d.module == module);
    let open = egui::Popup::is_id_open(&ctx, egui::Popup::default_response_id(&response));
    let lit = response.hovered() || open || held;
    if near || lit || response.has_focus() || seen(&ctx).touch {
        let skin = &app.skin;
        let painter = ui.painter();
        if lit {
            painter.rect_filled(rect.shrink(2.0), skin.radius, skin.hover);
        }
        if response.has_focus() {
            painter.rect_stroke(rect.shrink(1.0), skin.radius, ui.visuals().selection.stroke, egui::StrokeKind::Inside);
        }
        let ink = if held { skin.accent_2 } else if lit { skin.text } else { skin.muted };
        painter.text(rect.center(), Align2::CENTER_CENTER, icon::DOTS_SIX_VERTICAL, skin.font(15.0), ink);
    }
    if response.hovered() && !own_window && !held {
        ctx.set_cursor_icon(egui::CursorIcon::Grab);
    }
    let response = if open || held { response } else { response.on_hover_text(name) };
    egui::Popup::menu(&response).show(|ui| place_menu(app, ui, module));
}

fn grip_id(module: Module) -> egui::Id {
    egui::Id::unique(("dock-grip", module as u8))
}

/// Whether the pointer is over this part of the window.
fn over(ui: &Ui, rect: Rect) -> bool {
    ui.rect_contains_pointer(rect)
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
            (true, _, _) => area.frame(frame.inner_margin(egui::Margin::same(1))).exact_size(GRIP + 2.0).resizable(false),
            (_, Module::Tools, false) => area.frame(frame.inner_margin(egui::Margin::symmetric(4, 0))).exact_size(crate::ui::tool_size(app).x + 8.0).resizable(false),
            (_, Module::Tools, true) => area.frame(frame.inner_margin(egui::Margin::symmetric(6, 2))).exact_size(crate::ui::tool_size(app).y + 8.0).resizable(false),
            (_, Module::Options, true) => area.frame(frame.inner_margin(egui::Margin::symmetric(6, 0))).exact_size(44.0).resizable(false),
            _ => area.frame(frame.inner_margin(egui::Margin::same(8))).default_size(240.0).size_range(160.0..=520.0).resizable(true),
        };
        area.show(ui, |ui| {
            crate::access::called(ui, &module.title());
            let near = over(ui, ui.max_rect().expand(8.0));
            if across {
                ui.horizontal_centered(|ui| {
                    grip(app, ui, module, near);
                    if !slot.collapsed {
                        body(app, ui, module, Flow::Row);
                    }
                });
            } else {
                ui.vertical_centered(|ui| grip(app, ui, module, near));
                if slot.collapsed {
                    // Nothing more.
                } else if module == Module::Tools {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        body(app, ui, module, Flow::Column);
                        crate::access::follow(ui);
                    });
                } else {
                    // What does not fit goes behind its own button, not a scroll bar.
                    body(app, ui, module, Flow::Column);
                }
            }
        });
    }
}

/// The heading of a panel: its name, the fold arrow and the handle.
fn heading(app: &mut App, ui: &mut Ui, module: Module, foldable: bool, near: bool) {
    ui.horizontal(|ui| {
        let collapsed = app.settings.dock.slot(module).collapsed;
        let title = if module == Module::Form { crate::forms::title(app) } else { module.title() };
        if foldable {
            let arrow = if collapsed { icon::CARET_RIGHT } else { icon::CARET_DOWN };
            let name = format!("{}: {}", title, tr(if collapsed { "dock-unfold" } else { "dock-fold" }));
            let response = ui.add(egui::Button::new(RichText::new(arrow).color(app.skin.muted)).frame(false).min_size(Vec2::splat(GRIP)));
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
            if response.on_hover_text(tr(if collapsed { "dock-unfold" } else { "dock-fold" })).clicked() {
                app.settings.dock.toggle_fold(module);
            }
        }
        // Cut short before it runs into the buttons at the right.
        let buttons = if module == Module::Form { 3.0 } else { 2.0 };
        let room = (ui.available_width() - buttons * (GRIP + ui.spacing().item_spacing.x) - 6.0).max(GRIP);
        ui.scope(|ui| {
            ui.set_max_width(room);
            ui.add(egui::Label::new(RichText::new(title.to_uppercase()).small().color(app.skin.muted).strong()).truncate());
        });
        if module == Module::Terminal && !collapsed {
            crate::terminal::in_heading(app, ui);
        }
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            if module == Module::Form {
                crate::forms::close_button(app, ui);
            }
            grip(app, ui, module, near);
            let section = if module == Module::Form { crate::forms::help_section(app) } else { crate::manual::for_panel(module) };
            crate::ui::help_button(ui, section, &title);
        });
    });
}

fn card(app: &mut App, ui: &mut Ui, module: Module) {
    // A form that has just opened is brought into sight, its name first.
    let fresh = module == Module::Form && app.form.as_mut().is_some_and(|f| std::mem::take(&mut f.fresh));
    // Where it was a frame ago says whether the pointer is over it now.
    let near = seen(ui.ctx()).before[module as usize].is_some_and(|r| over(ui, r));
    let shown = app.skin.card().show(ui, |ui| {
        crate::access::called(ui, &module.title());
        ui.set_width(ui.available_width());
        heading(app, ui, module, true, near);
        if !app.settings.dock.slot(module).collapsed {
            body(app, ui, module, Flow::Free);
        }
    });
    // As much of it as is in sight.
    let rect = shown.response.rect.intersect(ui.clip_rect());
    see(ui.ctx(), |s| s.now[module as usize] = rect.is_positive().then_some(rect));
    if fresh {
        shown.response.scroll_to_me(Some(Align::Min));
    }
}

/// The panels docked to one side of the window, sharing one strip that
/// can be made wider or narrower.
pub fn cards(app: &mut App, ui: &mut Ui, side: Place) {
    // The terminal is no side panel: it stays when those are put away.
    let sides = app.settings.show_right_panel;
    let list: Vec<Module> = app.settings.dock.panels(side).into_iter().filter(|m| there(app, *m) && (sides || *m == Module::Terminal)).collect();
    if list.is_empty() {
        return;
    }
    let across = matches!(side, Place::Top | Place::Bottom);
    let frame = egui::Frame::new().fill(app.skin.panel).inner_margin(egui::Margin::same(8));
    let alone = list == [Module::Terminal];
    // Folded, the terminal leaves only its name.
    let folded = alone && across && app.settings.dock.slot(Module::Terminal).collapsed;
    let area = panel(side, egui::Id::unique(("dock-cards", side as u8, alone, folded))).frame(frame).resizable(!folded);
    let area = if folded { area.exact_size(GRIP + 36.0) } else if across && alone { area.default_size(190.0).size_range(110.0..=640.0) } else if across { area.default_size(250.0).size_range(90.0..=640.0) } else { area.default_size(340.0).size_range(240.0..=640.0) };
    area.show(ui, |ui| {
        if across {
            // Side by side, each scrolling on its own.
            ui.columns(list.len(), |columns| {
                for (column, module) in columns.iter_mut().zip(&list) {
                    // It scrolls by itself, below its buttons.
                    if *module == Module::Terminal {
                        card(app, column, *module);
                        continue;
                    }
                    egui::ScrollArea::vertical().id_salt(*module as u8).auto_shrink(false).show(column, |ui| {
                        card(app, ui, *module);
                        crate::access::follow(ui);
                    });
                }
            });
        } else {
            crate::panels::share_strip(app, ui.available_height(), &list);
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                for module in &list {
                    card(app, ui, *module);
                    ui.add_space(2.0);
                }
                // Tab brings what it stops on into sight.
                crate::access::follow(ui);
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
                let width = match module {
                    Module::Tools => 210.0,
                    Module::Terminal => 620.0,
                    _ => 300.0,
                };
                let mut window = egui::Window::new(module.title()).id(egui::Id::unique(("dock-float", module as u8)));
                // Let go of over the views: it floats where it was dropped.
                if let Some(at) = seen(&ctx).float_at[module as usize] {
                    see(&ctx, |s| s.float_at[module as usize] = None);
                    window = window.current_pos(at);
                }
                let shown = window
                    .frame(app.skin.window().inner_margin(egui::Margin::symmetric(12, 10)))
                    .default_width(width)
                    // Clear of the menus and of each other.
                    .default_pos(ctx.content_rect().left_top() + Vec2::new(380.0 + 36.0 * module as u8 as f32, 150.0 + 36.0 * module as u8 as f32))
                    .resizable(true)
                    .collapsible(true)
                    .open(&mut open)
                    .show(&ctx, |ui| {
                        let near = over(ui, ui.clip_rect());
                        ui.with_layout(egui::Layout::right_to_left(Align::Min), |ui| grip(app, ui, module, near));
                        if module == Module::Terminal {
                            body(app, ui, module, Flow::Free);
                            return;
                        }
                        egui::ScrollArea::vertical().max_height(560.0).show(ui, |ui| {
                            body(app, ui, module, Flow::Free);
                            crate::access::follow(ui);
                        });
                    });
                // Dragged by its title to a side of the window, it docks there.
                // The title is a widget of its own inside the window.
                let title = ctx.read_response(egui::Id::unique(("dock-float", module as u8)).with("__title_click"));
                if title.is_some_and(|t| t.drag_started()) || shown.is_some_and(|s| s.response.drag_started()) {
                    set_drag(&ctx, Some(Drag { module, window: true }));
                }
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
                    Module::Terminal => [900.0, 420.0],
                    _ => [360.0, 560.0],
                };
                let builder = egui::ViewportBuilder::default().with_title(format!("{} · Mechwright Studio", module.title())).with_inner_size(size).with_min_inner_size([160.0, 80.0]);
                let fill = app.skin.panel;
                let closed = ctx.show_viewport_immediate(egui::ViewportId::from_hash_of(("dock-window", module as u8)), builder, |ui, _| {
                    crate::ui::pass_keys(app, ui.ctx());
                    egui::Frame::new().fill(fill).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                        ui.set_min_size(ui.available_size());
                        // Alone in its window the handle is the way back, and
                        // there is nothing beside it to keep quiet for.
                        ui.with_layout(egui::Layout::right_to_left(Align::Min), |ui| grip(app, ui, module, true));
                        if module == Module::Terminal {
                            body(app, ui, module, Flow::Free);
                        } else {
                            egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| body(app, ui, module, Flow::Free));
                        }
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
    carry(app, &ctx);
}

/// The strip along one side of the views, `depth` deep.
fn band(side: Place, views: Rect, depth: f32) -> Rect {
    let mut band = views;
    match side {
        Place::Left => band.set_right(views.left() + depth),
        Place::Right => band.set_left(views.right() - depth),
        Place::Top => band.set_bottom(views.top() + depth),
        _ => band.set_top(views.bottom() - depth),
    }
    band
}

/// A piece that is being dragged: light the sides it can go to, mark the
/// place it would land on, and put it there when it is let go.
fn carry(app: &mut App, ctx: &egui::Context) {
    let Some(drag) = dragged(ctx) else { return };
    let (at, down, released) = ctx.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down(), i.pointer.primary_released()));
    let known = seen(ctx);
    let whole = ctx.content_rect();
    let views = known.views.unwrap_or(whole);
    let mut aim = aim(at, whole, views, if drag.window { REACH_WINDOW } else { REACH });
    if drag.window && aim == Aim::Float {
        aim = Aim::Stay;
    }
    let module = drag.module;
    let bar = module.is_bar();
    // The other panels on that side, and where those in sight are now.
    let others: Vec<Module> = match aim {
        Aim::Side(side) if !bar => app.settings.dock.panels(side).into_iter().filter(|m| *m != module && there(app, *m)).collect(),
        _ => Vec::new(),
    };
    let in_sight: Vec<(Module, Rect)> = others.iter().filter_map(|m| known.now[*m as usize].map(|r| (*m, r))).collect();
    let across = matches!(aim, Aim::Side(Place::Top | Place::Bottom));
    // Past the last one in sight comes the next one, which is scrolled away.
    let after_sight = || in_sight.last().and_then(|last| others.iter().skip_while(|m| **m != last.0).nth(1).copied());
    let before = at.and_then(|at| before(at, across, &in_sight)).or_else(after_sight);
    if !down {
        set_drag(ctx, None);
        if released {
            if let (Aim::Float, Some(at)) = (aim, at) {
                // The title of the window comes under the pointer.
                see(ctx, |s| s.float_at[module as usize] = Some((at - Vec2::new(24.0, 14.0)).max(views.min)));
            }
            if matches!(aim, Aim::Side(_)) && !bar {
                app.settings.show_right_panel = true;
            }
            app.settings.dock.land(module, aim, before);
        }
        return;
    }
    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    ctx.request_repaint();
    let skin = &app.skin;
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("dock-carry")));
    let quiet = Stroke::new(1.0, faded(skin.accent, 0.45));
    let strong = Stroke::new(2.0, skin.accent);
    let reach = REACH.min(views.width() / 4.0).min(views.height() / 4.0).max(0.0);
    for (side, arrow) in [(Place::Left, icon::ARROW_LINE_LEFT), (Place::Right, icon::ARROW_LINE_RIGHT), (Place::Top, icon::ARROW_LINE_UP), (Place::Bottom, icon::ARROW_LINE_DOWN)] {
        if aim != Aim::Side(side) {
            // Left and right stand between top and bottom.
            let upright = matches!(side, Place::Left | Place::Right);
            let strip = band(side, views, reach).shrink2(Vec2::new(2.0, if upright { reach } else { 2.0 }));
            painter.rect(strip, skin.radius, faded(skin.accent, 0.12), quiet, egui::StrokeKind::Inside);
            painter.text(strip.center(), Align2::CENTER_CENTER, arrow, skin.font(18.0), skin.accent_2);
        }
    }
    // The name of what would happen, on a plate of its own.
    let say = |middle: Pos2, text: String| {
        let galley = painter.layout_no_wrap(text, skin.font(13.0), skin.text);
        let plate = Rect::from_center_size(middle, galley.size() + Vec2::new(16.0, 8.0));
        let plate = plate.translate((whole.shrink(4.0).min - plate.min).max(Vec2::ZERO)).translate((whole.shrink(4.0).max - plate.max).min(Vec2::ZERO));
        painter.rect(plate, skin.radius, skin.elevated, strong, egui::StrokeKind::Inside);
        painter.galley(plate.min + Vec2::new(8.0, 4.0), galley, skin.text);
    };
    match (aim, at) {
        (Aim::Side(side), _) => {
            // Among panels: the strip they share, and a line where it goes in.
            let own = known.now[module as usize].filter(|_| app.settings.dock.slot(module).place == side);
            let strip = in_sight.iter().map(|p| p.1).chain(own).reduce(|a, b| a.union(b)).filter(|_| !in_sight.is_empty());
            let depth: f32 = if bar { 44.0 } else if across { 200.0 } else { 300.0 };
            let land = strip.unwrap_or_else(|| band(side, views, depth.min(views.width() / 2.0).min(views.height() / 2.0)));
            painter.rect(land.shrink(1.0), skin.radius, faded(skin.accent, 0.22), strong, egui::StrokeKind::Inside);
            if let Some(strip) = strip {
                let next = before.and_then(|b| in_sight.iter().find(|p| p.0 == b)).map(|p| p.1);
                let end = in_sight.last().map_or(strip, |p| p.1);
                let line = match (across, next) {
                    (false, Some(r)) => [r.left_top(), r.right_top()],
                    (false, None) => [end.left_bottom(), end.right_bottom()],
                    (true, Some(r)) => [r.left_top(), r.left_bottom()],
                    (true, None) => [end.right_top(), end.right_bottom()],
                };
                painter.line_segment(line, Stroke::new(4.0, skin.accent));
            }
            say(land.center(), format!("{}: {}", module.title(), tr(side.key())));
        }
        (Aim::Float, Some(at)) => {
            let ghost = Rect::from_min_size(at - Vec2::new(24.0, 14.0), if bar { Vec2::new(280.0, 56.0) } else { Vec2::new(280.0, 180.0) });
            painter.rect(ghost, skin.panel_radius, faded(skin.accent, 0.12), strong, egui::StrokeKind::Inside);
            say(ghost.center(), format!("{}: {}", module.title(), tr("dock-float")));
        }
        (_, Some(at)) if !drag.window => say(at + Vec2::new(0.0, 28.0), module.title()),
        _ => {}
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
                crate::panels::asked_for(app, module);
                ui.close();
            }
            crate::panels::window_choice(app, ui, module);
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
        // Put away by hand before there were steps, it comes with its step.
        let mut saved = serde_json::to_value(old).unwrap();
        saved["slots"].as_array_mut().unwrap().truncate(8);
        saved["slots"][Module::Print as usize]["place"] = "Hidden".into();
        saved["order"] = BEFORE_STEPS.to_vec().into();
        let read: Layout = serde_json::from_value(saved).unwrap();
        assert_eq!(read.slot(Module::Print).place, Place::Right);
        assert_eq!(read.order, usual_order());
    }

    #[test]
    fn settings_from_before_the_terminal_show_it_at_the_bottom() {
        let mut old = Layout::default();
        old.dock(Module::Motion, Place::Right, Some(Module::Parts));
        let mut saved = serde_json::to_value(old).unwrap();
        saved["slots"].as_array_mut().unwrap().truncate(7);
        saved["order"].as_array_mut().unwrap().truncate(7);
        let read: Layout = serde_json::from_value(saved).unwrap();
        assert_eq!(read, old);
        assert_eq!(read.panels(Place::Bottom), [Module::Terminal]);
    }

    #[test]
    fn settings_from_before_pieces_had_an_order_are_kept() {
        let mut old = Layout::default();
        old.put(Module::Motion, Place::Float);
        let mut saved = serde_json::to_value(old).unwrap();
        saved.as_object_mut().unwrap().remove("order");
        let read: Layout = serde_json::from_value(saved).unwrap();
        assert_eq!(read, old);
        assert_eq!(read.panels(Place::Right), [Module::Form, Module::Print, Module::Materials, Module::Parts, Module::Properties]);
    }

    fn window() -> (Rect, Rect) {
        // A window of 1000 by 700 with bars and panels around views of 600 by 500.
        (Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0)), Rect::from_min_size(Pos2::new(80.0, 110.0), Vec2::new(600.0, 500.0)))
    }

    #[test]
    fn a_dragged_piece_aims_at_the_side_it_is_nearest_or_floats() {
        let (whole, views) = window();
        let at = |x: f32, y: f32| aim(Some(Pos2::new(x, y)), whole, views, REACH);
        // The middle of the views: it floats.
        assert_eq!(at(380.0, 360.0), Aim::Float);
        assert_eq!(at(130.0, 360.0), Aim::Float);
        // The edges of the views, and everything docked around them.
        assert_eq!(at(100.0, 360.0), Aim::Side(Place::Left));
        assert_eq!(at(30.0, 360.0), Aim::Side(Place::Left));
        assert_eq!(at(660.0, 360.0), Aim::Side(Place::Right));
        assert_eq!(at(900.0, 360.0), Aim::Side(Place::Right));
        assert_eq!(at(380.0, 120.0), Aim::Side(Place::Top));
        assert_eq!(at(380.0, 20.0), Aim::Side(Place::Top));
        assert_eq!(at(380.0, 600.0), Aim::Side(Place::Bottom));
        assert_eq!(at(380.0, 690.0), Aim::Side(Place::Bottom));
        // A corner goes to the side the pointer is deeper in.
        assert_eq!(at(90.0, 130.0), Aim::Side(Place::Left));
        assert_eq!(at(110.0, 112.0), Aim::Side(Place::Top));
        // Outside the window, or with no pointer, nothing changes.
        assert_eq!(at(1200.0, 360.0), Aim::Stay);
        assert_eq!(aim(None, whole, views, REACH), Aim::Stay);
        // A floating window dragged by its title docks only at the very edge.
        assert_eq!(aim(Some(Pos2::new(100.0, 360.0)), whole, views, REACH_WINDOW), Aim::Float);
        assert_eq!(aim(Some(Pos2::new(84.0, 360.0)), whole, views, REACH_WINDOW), Aim::Side(Place::Left));
        // Small views keep a middle to drop on.
        let small = Rect::from_min_size(Pos2::new(80.0, 110.0), Vec2::new(120.0, 100.0));
        assert_eq!(aim(Some(small.center()), whole, small, REACH), Aim::Float);
    }

    #[test]
    fn a_panel_goes_in_front_of_the_one_the_pointer_has_not_passed() {
        let strip = |top: f32| Rect::from_min_size(Pos2::new(700.0, top), Vec2::new(300.0, 200.0));
        let panels = [(Module::Parts, strip(100.0)), (Module::Properties, strip(300.0))];
        assert_eq!(before(Pos2::new(800.0, 150.0), false, &panels), Some(Module::Parts));
        assert_eq!(before(Pos2::new(800.0, 250.0), false, &panels), Some(Module::Properties));
        assert_eq!(before(Pos2::new(800.0, 450.0), false, &panels), None);
        // Side by side along the top or bottom, it is left and right that count.
        let beside = [(Module::Parts, Rect::from_min_size(Pos2::new(0.0, 500.0), Vec2::new(300.0, 200.0))), (Module::Motion, Rect::from_min_size(Pos2::new(300.0, 500.0), Vec2::new(300.0, 200.0)))];
        assert_eq!(before(Pos2::new(200.0, 690.0), true, &beside), Some(Module::Motion));
        assert_eq!(before(Pos2::new(500.0, 510.0), true, &beside), None);
        assert_eq!(before(Pos2::new(500.0, 510.0), true, &[]), None);
    }

    #[test]
    fn letting_go_docks_floats_or_changes_nothing() {
        let mut layout = Layout::default();
        // To another side.
        layout.land(Module::Parts, Aim::Side(Place::Left), None);
        assert_eq!(layout.slot(Module::Parts).place, Place::Left);
        assert_eq!(layout.slot(Module::Parts).home, Place::Left);
        assert_eq!(layout.panels(Place::Right), [Module::Form, Module::Print, Module::Materials, Module::Motion, Module::Properties]);
        // Over the views; closing the window later takes it back to that side.
        layout.land(Module::Parts, Aim::Float, None);
        assert_eq!(layout.slot(Module::Parts).place, Place::Float);
        layout.send_home(Module::Parts);
        assert_eq!(layout.slot(Module::Parts).place, Place::Left);
        // Outside the window.
        let was = layout;
        layout.land(Module::Parts, Aim::Stay, None);
        assert_eq!(layout, was);
        // A bar goes to any side as well, and a floating piece back to one.
        layout.land(Module::Options, Aim::Side(Place::Bottom), None);
        assert_eq!(layout.slot(Module::Options).place, Place::Bottom);
        layout.put(Module::Motion, Place::Float);
        layout.land(Module::Motion, Aim::Side(Place::Right), None);
        assert_eq!(layout.slot(Module::Motion).place, Place::Right);
        // The form of what is being set up is never hidden, only closed.
        layout.land(Module::Form, Aim::Float, None);
        assert_eq!(layout.slot(Module::Form).place, Place::Float);
    }

    #[test]
    fn panels_on_one_side_take_the_order_they_are_dropped_in() {
        let mut layout = Layout::default();
        let shown = |layout: &Layout| -> Vec<Module> { layout.panels(Place::Right).into_iter().filter(|m| *m != Module::Form).collect() };
        layout.put(Module::Print, Place::Left);
        layout.put(Module::Materials, Place::Left);
        assert_eq!(shown(&layout), [Module::Motion, Module::Parts, Module::Properties]);
        // Parts under Properties.
        layout.dock(Module::Parts, Place::Right, None);
        assert_eq!(shown(&layout), [Module::Motion, Module::Properties, Module::Parts]);
        layout.dock(Module::Motion, Place::Right, None);
        // Motion to the top.
        layout.dock(Module::Motion, Place::Right, Some(Module::Properties));
        assert_eq!(shown(&layout), [Module::Motion, Module::Properties, Module::Parts]);
        // To the end.
        layout.dock(Module::Motion, Place::Right, None);
        assert_eq!(shown(&layout), [Module::Properties, Module::Parts, Module::Motion]);
        // From another side, between two.
        layout.dock(Module::Print, Place::Right, Some(Module::Parts));
        assert_eq!(shown(&layout), [Module::Properties, Module::Print, Module::Parts, Module::Motion]);
        // The order is kept in the settings, and the bars keep theirs.
        let text = serde_json::to_string(&layout).unwrap();
        assert_eq!(serde_json::from_str::<Layout>(&text).unwrap(), layout);
        let bars = layout.order;
        layout.dock(Module::Tools, Place::Top, Some(Module::Options));
        assert_eq!(layout.order, bars);
        assert_eq!(layout.slot(Module::Tools).place, Place::Top);
    }

    /// One frame of the window: the bars and panels around the views,
    /// with what the pointer does in it.
    fn frame(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) {
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))), events, ..Default::default() };
        ctx.run_ui(input, |ui| {
            begin(ui.ctx());
            for side in [Place::Top, Place::Left, Place::Right] {
                bars(app, ui, side);
                cards(app, ui, side);
            }
            egui::CentralPanel::default().show(ui, |ui| views_are(ui.ctx(), ui.available_rect_before_wrap()));
            detached(app, ui);
        })
        .textures_delta
        .clear();
    }

    fn press(at: Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }
    }

    /// Press on the handle of a piece and take it to a place, in steps.
    fn carry_to(app: &mut App, ctx: &egui::Context, module: Module, to: Pos2) {
        frame(app, ctx, Vec::new());
        frame(app, ctx, Vec::new());
        let from = ctx.read_response(grip_id(module)).expect("the handle is drawn").rect.center();
        frame(app, ctx, vec![egui::Event::PointerMoved(from)]);
        frame(app, ctx, vec![press(from, true)]);
        for step in 1..=4 {
            frame(app, ctx, vec![egui::Event::PointerMoved(from + (to - from) * (step as f32 / 4.0))]);
        }
    }

    #[test]
    fn dragging_a_handle_moves_the_piece_and_esc_puts_it_back() {
        let (mut app, ctx) = crate::command::tests::app("dock-drag");
        app.settings.panels.motion_always = true;
        let start = app.settings.dock;
        // To the left edge of the window.
        let left = Pos2::new(10.0, 400.0);
        carry_to(&mut app, &ctx, Module::Properties, left);
        assert_eq!(app.settings.dock, start, "nothing moves before it is let go");
        frame(&mut app, &ctx, vec![press(left, false)]);
        assert_eq!(app.settings.dock.slot(Module::Properties).place, Place::Left);
        // Over the views it floats, where it was dropped.
        let middle = Pos2::new(500.0, 400.0);
        carry_to(&mut app, &ctx, Module::Properties, middle);
        frame(&mut app, &ctx, vec![press(middle, false)]);
        assert_eq!(app.settings.dock.slot(Module::Properties).place, Place::Float);
        frame(&mut app, &ctx, Vec::new());
        frame(&mut app, &ctx, Vec::new());
        let floats = ctx.read_response(grip_id(Module::Properties)).unwrap().rect;
        assert!((floats.center() - middle).length() < 400.0 && floats.top() >= middle.y - 20.0, "{floats:?}");
        // Esc while it is held: it stays, and the keys go on as usual after that.
        let was = app.settings.dock;
        carry_to(&mut app, &ctx, Module::Parts, left);
        frame(&mut app, &ctx, vec![egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }]);
        frame(&mut app, &ctx, vec![press(left, false)]);
        assert_eq!(app.settings.dock, was);
        // Under the next panel of the same side.
        app.settings.dock = Layout::default();
        frame(&mut app, &ctx, Vec::new());
        frame(&mut app, &ctx, Vec::new());
        let below = ctx.read_response(grip_id(Module::Properties)).unwrap().rect.center() + Vec2::new(-100.0, 200.0);
        carry_to(&mut app, &ctx, Module::Parts, below);
        frame(&mut app, &ctx, vec![press(below, false)]);
        assert_eq!(app.settings.dock.panels(Place::Right).last(), Some(&Module::Parts));
    }

    #[test]
    fn a_click_on_a_handle_opens_its_menu_and_tab_reaches_every_handle() {
        let (mut app, ctx) = crate::command::tests::app("dock-click");
        app.settings.panels.motion_always = true;
        frame(&mut app, &ctx, Vec::new());
        frame(&mut app, &ctx, Vec::new());
        let grip = ctx.read_response(grip_id(Module::Parts)).unwrap();
        assert!(grip.rect.width() >= GRIP && grip.rect.height() >= GRIP);
        let at = grip.rect.center();
        frame(&mut app, &ctx, vec![egui::Event::PointerMoved(at)]);
        frame(&mut app, &ctx, vec![press(at, true)]);
        frame(&mut app, &ctx, vec![press(at, false)]);
        frame(&mut app, &ctx, Vec::new());
        assert!(egui::Popup::is_id_open(&ctx, egui::Popup::default_response_id(&grip)));
        assert_eq!(app.settings.dock, Layout::default(), "a click moves nothing");
        // Every handle can be reached with Tab.
        for module in [Module::Tools, Module::Options, Module::Parts, Module::Properties, Module::Motion] {
            let grip = ctx.read_response(grip_id(module)).unwrap_or_else(|| panic!("{module:?} has no handle"));
            assert!(grip.sense.is_focusable(), "{module:?}");
        }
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
