//! The app without a mouse, with a screen reader and with large text.
//!
//! The keys are either in a view, where they draw, move and change things,
//! or on one control, which then has a ring around it. Tab goes from one
//! control to the next, F6 from one area of the window to the next and
//! back to the view. What happens is also said in words.

use eframe::egui::{self, Event, FocusDirection, Id, Key, Rect, Sense, Ui, Vec2};
use gp_kernel::glam::DVec3;

use crate::app::{App, Draft, Mode, Tool};
use crate::dock::Place;
use crate::i18n::{tr, trf};

/// The parts of the window that F6 goes through.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Area {
    Menu,
    Bars(Place),
    Cards(Place),
    Tabs,
    View,
    Status,
    /// Everything that lies over the window: dialogs and loose panels.
    Windows,
}

/// The order of F6: from the view to the panels on its right, down to the
/// status bar, then from the top of the window back to the view.
const ORDER: [Area; 13] = [
    Area::Menu,
    Area::Bars(Place::Top),
    Area::Cards(Place::Top),
    Area::Tabs,
    Area::Bars(Place::Left),
    Area::Cards(Place::Left),
    Area::View,
    Area::Cards(Place::Right),
    Area::Bars(Place::Right),
    Area::Cards(Place::Bottom),
    Area::Bars(Place::Bottom),
    Area::Status,
    Area::Windows,
];

/// F6 on its way to an area.
struct Going {
    to: Area,
    back: bool,
    /// The area that was offered the keys in this frame.
    offered: bool,
    tries: usize,
    frames: u8,
}

#[derive(Default)]
pub struct State {
    /// The last thing used was a key and not the pointer: the ring shows.
    pub keys: bool,
    /// The keys came to the view by Tab or F6: it gets an outline.
    pub in_view: bool,
    /// Tab was pressed in the view in this frame.
    pub tab: bool,
    /// Esc has left a control or closed a list in this frame; it does no more.
    pub esc_used: bool,
    going: Option<Going>,
    /// What was left of the window when each area began, last frame and now.
    left: Vec<(Area, Rect)>,
    now: Vec<(Area, Rect)>,
    said: String,
    focus_before: Option<Id>,
    /// The toolbar has too little room for the names under its icons.
    pub tight_tools: bool,
    /// For a test that goes through every control: a view keeps the focus
    /// like a button, so that Tab goes on past it.
    #[cfg(test)]
    pub walk: bool,
}

/// What the windows that keep the focus share; they have no `App` at hand.
#[derive(Clone, Default)]
struct Shared {
    keys: bool,
    /// Tab was pressed with no control chosen: true for Shift+Tab.
    loose_tab: Option<bool>,
    kept: Vec<Kept>,
    /// The frame in which the focus was last inside one of them.
    inside: u64,
    /// Where the focus went by key, for a list to scroll to.
    moved: Option<(u64, egui::LayerId, Rect)>,
    /// The frame in which a window that opened by key took the keys.
    fresh: u64,
}

#[derive(Clone)]
struct Kept {
    id: Id,
    seen: u64,
    /// What had the focus before it opened.
    back: Option<Id>,
    /// Times in a row the focus went round with nothing to stop on.
    idle: u8,
    /// Opened by key, and its first control has not taken the keys yet.
    fresh: bool,
}

fn shared<R>(ctx: &egui::Context, f: impl FnOnce(&mut Shared) -> R) -> R {
    ctx.data_mut(|d| f(d.get_temp_mut_or_default::<Shared>(Id::unique("access"))))
}

/// Whether the system asks for less movement on screen.
pub fn calm() -> bool {
    static CALM: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CALM.get_or_init(system_calm)
}

#[cfg(windows)]
fn system_calm() -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SystemParametersInfoW(action: u32, param: u32, value: *mut core::ffi::c_void, change: u32) -> i32;
    }
    // "Show animations in Windows", as the Settings app calls it.
    const GET_CLIENT_AREA_ANIMATION: u32 = 0x1042;
    let mut on: i32 = 1;
    // SAFETY: the call writes one BOOL to the address it is given.
    let read = unsafe { SystemParametersInfoW(GET_CLIENT_AREA_ANIMATION, 0, (&raw mut on).cast(), 0) };
    read != 0 && on == 0
}

#[cfg(not(windows))]
fn system_calm() -> bool {
    false
}

/// Icons are letters of a private font; read aloud they are noise.
fn is_icon(c: char) -> bool {
    ('\u{e000}'..='\u{f8ff}').contains(&c)
}

/// A text without its icons. None when it has none.
pub fn without_icons(text: &str) -> Option<String> {
    if !text.chars().any(is_icon) {
        return None;
    }
    let rest: String = text.chars().filter(|c| !is_icon(*c)).collect();
    Some(rest.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// Takes the icons out of everything a screen reader is given.
struct Spoken;

impl egui::plugin::Plugin for Spoken {
    fn debug_name(&self) -> &'static str {
        "spoken names"
    }

    fn output_hook(&mut self, ctx: &egui::Context, output: &mut egui::FullOutput) {
        let Some(update) = &mut output.platform_output.accesskit_update else { return };
        for (_, node) in &mut update.nodes {
            match node.label().and_then(without_icons) {
                Some(name) if name.is_empty() => {
                    // Nothing is left to say. The icon stays known to tools
                    // that look for controls without a name.
                    let icon = node.label().and_then(|l| l.chars().find(|c| is_icon(*c))).map_or(0, u32::from);
                    node.set_author_id(format!("icon-{icon:x}"));
                    node.clear_label();
                }
                Some(name) => node.set_label(name),
                None => {}
            }
            if let Some(value) = node.value().and_then(without_icons) {
                // An icon that stands alone says its tip, or nothing.
                match node.label().filter(|_| value.is_empty() && node.role() == egui::accesskit::Role::Label).map(str::to_owned) {
                    Some(tip) => node.set_value(tip),
                    None if value.is_empty() && node.role() == egui::accesskit::Role::Label => node.set_hidden(),
                    None => node.set_value(value),
                }
            }
            // The one name that egui gives by itself, in English.
            if node.role() == egui::accesskit::Role::Splitter {
                let across = node.bounds().is_some_and(|b| b.x1 - b.x0 > b.y1 - b.y0);
                node.set_label(tr(if across { "panel-resize-height" } else { "panel-resize" }));
            }
        }
        name_by_labels(&mut update.nodes);
        places(&mut update.nodes, ctx.content_rect());
        if let Some(watched) = ctx.data(|d| d.get_temp::<Watched>(Id::unique("watched"))) {
            *watched.lock().unwrap_or_else(|e| e.into_inner()) = (drawn(&update.nodes), worded(&update.nodes));
        }
    }
}

/// The controls of the last frame, by the names a screen reader gives them.
/// The lessons find through it what they point at, in every language.
type Watched = std::sync::Arc<std::sync::Mutex<(Vec<Drawn>, Vec<Rect>)>>;

#[derive(Clone, Debug)]
pub struct Drawn {
    pub name: String,
    pub rect: Rect,
    pub node: egui::accesskit::NodeId,
    /// Grey for now.
    pub off: bool,
}

fn drawn(nodes: &Nodes) -> Vec<Drawn> {
    use egui::accesskit::{Action, Role};
    let used = |n: &egui::accesskit::Node| !n.is_hidden() && (n.supports_action(Action::Click) || n.supports_action(Action::Focus)) && !matches!(n.role(), Role::Pane | Role::Group | Role::GenericContainer);
    nodes
        .iter()
        .filter(|(_, n)| used(n))
        .filter_map(|(node, n)| {
            let b = n.bounds()?;
            let rect = Rect::from_min_max(egui::pos2(b.x0 as f32, b.y0 as f32), egui::pos2(b.x1 as f32, b.y1 as f32));
            Some(Drawn { name: n.label().or_else(|| n.placeholder())?.trim().to_owned(), rect, node: *node, off: n.is_disabled() })
        })
        .collect()
}

/// Where words stand that are no control, such as the name before a field.
fn worded(nodes: &Nodes) -> Vec<Rect> {
    let words = nodes.iter().filter(|(_, n)| n.role() == egui::accesskit::Role::Label && !n.is_hidden());
    words.filter_map(|(_, n)| n.bounds()).map(|b| Rect::from_min_max(egui::pos2(b.x0 as f32, b.y0 as f32), egui::pos2(b.x1 as f32, b.y1 as f32))).collect()
}

/// From now on the controls are kept to be found by name. What is told to a
/// screen reader is needed for it, so that goes on until the program ends:
/// a reader that was started meanwhile must not be cut off.
pub fn watch(ctx: &egui::Context) {
    if ctx.data(|d| d.get_temp::<Watched>(Id::unique("watched"))).is_none() {
        ctx.enable_accesskit();
        ctx.data_mut(|d| d.insert_temp(Id::unique("watched"), Watched::default()));
        ctx.request_repaint();
    }
}

/// The control with this text, or the field behind it: "Teeth" finds
/// "Teeth, 20". Of several the first as they are read.
pub fn find(ctx: &egui::Context, text: &str) -> Option<Drawn> {
    let watched = ctx.data(|d| d.get_temp::<Watched>(Id::unique("watched")))?;
    let all = watched.lock().unwrap_or_else(|e| e.into_inner());
    let text = text.trim().trim_end_matches('…');
    let rank = |d: &Drawn| {
        let rest = d.name.strip_prefix(text)?;
        match rest.chars().next() {
            None | Some('…') => Some(0),
            Some(',' | ':') => Some(1),
            // A menu item with its key behind it.
            Some(' ') => Some(2),
            _ => None,
        }
    };
    all.0.iter().filter_map(|d| Some((rank(d)?, d))).min_by(|(a, x), (b, y)| a.cmp(b).then(x.rect.min.y.total_cmp(&y.rect.min.y)).then(x.rect.min.x.total_cmp(&y.rect.min.x))).map(|f| f.1.clone())
}

/// Where controls and words are, for what must not lie over them.
pub fn controls(ctx: &egui::Context) -> Vec<Rect> {
    let Some(watched) = ctx.data(|d| d.get_temp::<Watched>(Id::unique("watched"))) else { return Vec::new() };
    let all = watched.lock().unwrap_or_else(|e| e.into_inner());
    all.0.iter().map(|d| d.rect).chain(all.1.iter().copied()).collect()
}

/// The part of it that is in sight; nothing when it is scrolled away.
pub fn in_sight(ctx: &egui::Context, d: &Drawn) -> Option<Rect> {
    // SAFETY: the number is that of an `Id`, which is where it came from.
    #[allow(unsafe_code)]
    let id = unsafe { Id::from_high_entropy_bits(d.node.0) };
    let r = ctx.read_response(id)?;
    let seen = r.rect.intersect(r.interact_rect).intersect(ctx.content_rect());
    (seen.is_positive() && seen.height() >= r.rect.height().min(18.0) - 1.0).then_some(seen)
}

/// The names of everything that can be used now, for a lesson that does not
/// find what it points at.
#[cfg(test)]
pub fn names(ctx: &egui::Context) -> Vec<String> {
    let watched = ctx.data(|d| d.get_temp::<Watched>(Id::unique("watched"))).unwrap_or_default();
    let all = watched.lock().unwrap_or_else(|e| e.into_inner());
    all.0.iter().map(|d| format!("{} @{:.0},{:.0}", d.name, d.rect.center().x, d.rect.center().y)).collect()
}

type Nodes = Vec<(egui::accesskit::NodeId, egui::accesskit::Node)>;

/// The areas of the window get the place of what is in them, which is what
/// a screen reader puts its frame around. An area without a name only
/// holds others, and is passed over.
fn places(nodes: &mut Nodes, window: Rect) {
    use egui::accesskit::{Rect as Place, Role};
    let index: std::collections::HashMap<_, _> = nodes.iter().enumerate().map(|(i, n)| (n.0, i)).collect();
    let mut parent = vec![None; nodes.len()];
    for (i, (_, node)) in nodes.iter().enumerate() {
        for child in node.children().iter().filter_map(|c| index.get(c)) {
            parent[*child] = Some(i);
        }
    }
    let area = |n: &egui::accesskit::Node| matches!(n.role(), Role::Pane | Role::Group) && n.bounds().is_none();
    let mut whole: Vec<Option<Place>> = vec![None; nodes.len()];
    for (i, (_, node)) in nodes.iter().enumerate() {
        let Some(b) = node.bounds().filter(|b| b.x1 > b.x0 && b.y1 > b.y0) else { continue };
        let mut up = parent[i];
        while let Some(at) = up {
            if area(&nodes[at].1) {
                whole[at] = Some(whole[at].map_or(b, |w| w.union(b)));
            }
            up = parent[at];
        }
    }
    let window = Place::new(window.min.x.into(), window.min.y.into(), window.max.x.into(), window.max.y.into());
    for ((_, node), whole) in nodes.iter_mut().zip(whole) {
        if node.role() == Role::Pane && node.label().is_none() {
            node.set_role(Role::GenericContainer);
        } else if let Some(w) = whole {
            node.set_bounds(w.intersect(window));
        }
    }
}

/// An area of the window by its name: a screen reader says it on the way
/// in, and can go from one to the next.
pub fn called(ui: &Ui, name: &str) {
    ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
        node.set_role(egui::accesskit::Role::Pane);
        node.set_label(name);
    });
}

/// What a control does, and to which of several things that look alike.
pub fn of(whose: &str, what: &str) -> String {
    format!("{whose}, {what}")
}

/// Whether a field has only its unit or its axis for a name.
fn says_little(node: &egui::accesskit::Node) -> bool {
    use egui::accesskit::Role;
    match node.role() {
        // A list to choose from is named after what is chosen in it.
        Role::ComboBox | Role::SpinButton | Role::Slider => true,
        _ => node.label().is_none_or(|l| l.trim().is_empty()),
    }
}

/// A field takes the name of the text beside it, as the eye does: the
/// label to its left on the same line, or else the one right above it.
/// "Width" and "40 mm" become "Width, 40 mm". A heading that opens what is
/// below it counts as such a text, and the next fields of a row are named
/// like the first: "Position, X", "Position, Y".
fn name_by_labels(nodes: &mut Nodes) {
    use egui::accesskit::{Action, Role};
    let mut parent = std::collections::HashMap::new();
    for (id, node) in nodes.iter() {
        for child in node.children() {
            parent.insert(*child, *id);
        }
    }
    // The cell and the row a thing stands in: a few steps up from it. A
    // control may sit deeper in its row than the name of the row does.
    let homes = |id: &egui::accesskit::NodeId, steps: usize| {
        let mut homes = Vec::with_capacity(steps);
        let mut at = *id;
        while let Some(up) = parent.get(&at).filter(|_| homes.len() < steps) {
            homes.push(*up);
            at = *up;
        }
        homes
    };
    let near = |a: &[egui::accesskit::NodeId], b: &[egui::accesskit::NodeId]| a.iter().any(|x| b.contains(x));
    // Texts that stand alone: where they are and what they say.
    let labels: Vec<_> = nodes
        .iter()
        .filter(|(_, n)| n.role() == Role::Label && !n.supports_action(Action::Focus))
        .filter_map(|(id, n)| Some((homes(id, 3), n.bounds()?, n.value().map(str::trim).filter(|t| !t.is_empty())?.to_owned())))
        .collect();
    let headings: Vec<_> = nodes
        .iter()
        .filter(|(_, n)| n.role() == Role::Button && n.toggled() == Some(egui::accesskit::Toggled::True))
        .filter_map(|(id, n)| Some((homes(id, 3), n.bounds()?, n.label().map(str::trim).filter(|t| !t.is_empty())?.to_owned())))
        .collect();
    // The fields that have a name so far: home, place, and the text.
    let mut before: Vec<(Vec<egui::accesskit::NodeId>, egui::accesskit::Rect, String)> = Vec::new();
    // As they are read: line by line, from the left.
    let mut order: Vec<(usize, f64, f64)> = nodes.iter().enumerate().filter_map(|(i, n)| n.1.bounds().map(|b| (i, b.y0, b.x0))).collect();
    order.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.2.total_cmp(&b.2)));
    for (i, ..) in order {
        let (id, node) = &mut nodes[i];
        if !node.supports_action(Action::Focus) || node.is_hidden() || !node.labelled_by().is_empty() || !says_little(node) {
            continue;
        }
        let Some(at) = node.bounds() else { continue };
        let home = homes(id, 6);
        let middle = (at.y0 + at.y1) / 2.0;
        let beside = labels
            .iter()
            .filter(|(p, l, _)| near(p, &home) && l.x1 <= at.x0 + 2.0 && at.x0 - l.x1 < 280.0 && l.y0 - 3.0 <= middle && middle <= l.y1 + 3.0)
            .max_by(|a, b| a.1.x1.total_cmp(&b.1.x1));
        // Only an axis or a unit for a name: "X", "°".
        let bare = node.label().is_none_or(|own| !own.split(|c: char| !c.is_alphabetic()).any(|word| word.chars().count() > 1) || own.trim() == "mm");
        let above = || labels.iter().chain(headings.iter().filter(|_| bare)).filter(|(p, l, _)| near(p, &home) && l.y1 <= at.y0 + 2.0 && at.y0 - l.y1 < 14.0 && (l.x0 - at.x0).abs() < 14.0).max_by(|a, b| a.1.y1.total_cmp(&b.1.y1));
        let row = || {
            let same = |(p, l, _): &&(Vec<_>, egui::accesskit::Rect, String)| near(&p[..p.len().min(3)], &home) && l.x1 <= at.x0 + 2.0 && (l.y0 + l.y1 - 2.0 * middle).abs() < 4.0;
            before.iter().filter(|_| bare).filter(same).max_by(|a, b| a.1.x1.total_cmp(&b.1.x1))
        };
        let Some((_, _, text)) = beside.or_else(above).or_else(row) else { continue };
        let text = text.trim_end_matches(':').to_owned();
        before.push((home, at, text.clone()));
        // It says by itself what it belongs to.
        if node.label().is_some_and(|own| own.starts_with(text.as_str())) {
            continue;
        }
        let name = match node.label().map(str::trim).filter(|own| !own.is_empty() && *own != text) {
            Some(own) => format!("{text}, {own}"),
            None => text,
        };
        node.set_label(name);
    }
}

/// A name for a control that shows only an icon, with its tip.
pub fn tip(response: egui::Response, name: impl Into<String>) -> egui::Response {
    let name = name.into();
    response.on_hover_text(name.as_str()).accessible_name(name)
}

/// Say something to a screen reader: a result, or where the keys are now.
pub fn say(app: &mut App, text: impl Into<String>) {
    let text = text.into();
    // The same words twice in a row are still said twice.
    let again = app.access.said == text;
    app.access.said = if again { format!("{text}\u{200b}") } else { text };
}

/// The views that are in the window now.
fn shown(app: &App) -> Vec<usize> {
    let out = app.settings.views_out;
    if app.settings.four_views { app.settings.view_layout.views().iter().copied().filter(|i| !out[*i]).collect() } else { vec![app.active_view] }
}

fn step(area: Area, back: bool) -> Area {
    let at = ORDER.iter().position(|a| *a == area).unwrap_or(0);
    ORDER[(at + if back { ORDER.len() - 1 } else { 1 }) % ORDER.len()]
}

/// Whether Tab belongs to the view now, and not to a list or a question.
fn view_has_tab(app: &App, ctx: &egui::Context) -> bool {
    app.confirm_discard.is_none() && !app.command.open && app.command.form.is_none() && app.pie.is_none() && app.flyout.is_none() && !egui::Popup::is_any_open(ctx)
}

/// Look at the keys of this frame before anything else does.
pub fn input(app: &mut App, ctx: &egui::Context, raw: &mut egui::RawInput) {
    let focused = ctx.memory(|m| m.focused());
    let plain = |m: &egui::Modifiers| !m.ctrl && !m.command && !m.alt;
    let a = &mut app.access;
    (a.tab, a.esc_used) = (false, false);
    let (mut tab, mut esc) = (None, false);
    for event in &raw.events {
        match event {
            Event::PointerButton { pressed: true, .. } => (a.keys, a.in_view) = (false, false),
            Event::Key { key, pressed: true, modifiers, .. } => {
                a.keys = true;
                match key {
                    Key::Tab if plain(modifiers) => tab = Some(modifiers.shift),
                    Key::Escape if modifiers.is_none() => esc = true,
                    _ => {}
                }
            }
            _ => {}
        }
    }
    let nr = ctx.cumulative_frame_nr();
    let keys = a.keys;
    let (windows, inside) = shared(ctx, |s| {
        s.keys = keys;
        s.loose_tab = None;
        (s.kept.iter().any(|k| k.seen + 1 >= nr), s.inside + 1 >= nr)
    });
    if let (Some(back), None) = (tab, focused) {
        if view_has_tab(app, ctx) && !windows && crate::start::shows(app) {
            // The start screen stands where the views are: Tab goes into it.
            raw.events.retain(|e| !matches!(e, Event::Key { key: Key::Tab, modifiers, .. } if plain(modifiers)));
            app.access.going = Some(Going { to: Area::View, back, offered: false, tries: 0, frames: 0 });
        } else if view_has_tab(app, ctx) && !windows {
            // In a view Tab changes the shape; F6 is the way out of it.
            raw.events.retain(|e| !matches!(e, Event::Key { key: Key::Tab, modifiers, .. } if plain(modifiers)));
            app.access.tab = !back;
        } else {
            shared(ctx, |s| s.loose_tab = Some(back));
        }
    }
    // Esc goes back one step: out of a control, or out of an open list.
    if esc && (egui::Popup::is_any_open(ctx) || (focused.is_some() && !inside)) {
        app.access.esc_used = true;
    }
}

/// Whether the area that was offered the keys took them.
fn settle(app: &mut App, ctx: &egui::Context) {
    let a = &mut app.access;
    let Some(going) = &mut a.going else { return };
    if !std::mem::take(&mut going.offered) {
        return;
    }
    if ctx.memory(|m| m.focused()).is_some() {
        a.going = None;
        a.in_view = false;
        return;
    }
    // Nothing there to stop on: on to the next one.
    ctx.memory_mut(|m| m.move_focus(FocusDirection::None));
    going.to = step(going.to, going.back);
    going.tries += 1;
    going.frames = 0;
    if going.tries > ORDER.len() {
        a.going = None;
    }
    ctx.request_repaint();
}

/// An area of the window begins here. Call it before the area is drawn,
/// with the `Ui` of the whole window.
pub fn area(app: &mut App, ui: &Ui, area: Area) {
    let ctx = ui.ctx();
    settle(app, ctx);
    if area == Area::Menu {
        app.access.now.clear();
    }
    let left = if area == Area::Windows { Rect::NOTHING } else { ui.available_rect_before_wrap() };
    app.access.now.push((area, left));
    // The start screen is made of controls, like a panel.
    let start = crate::start::shows(app);
    let Some(going) = &mut app.access.going else { return };
    if going.to != area {
        return;
    }
    if area == Area::View && !start {
        let back = going.back;
        app.access.going = None;
        app.access.in_view = true;
        ctx.memory_mut(|m| m.stop_text_input());
        // Several views are gone through one by one.
        let views = shown(app);
        if let Some(view) = if back { views.last() } else { views.first() } {
            app.active_view = *view;
        }
        arrive(app);
        return;
    }
    // The first control drawn from here on takes the keys.
    ctx.memory_mut(|m| {
        m.stop_text_input();
        m.move_focus(FocusDirection::Next);
    });
    going.offered = true;
}

/// The area that has the keys now.
fn here(app: &App, ctx: &egui::Context) -> Area {
    let Some(response) = ctx.memory(|m| m.focused()).and_then(|id| ctx.read_response(id)) else { return Area::View };
    if response.layer_id.order != egui::Order::Background {
        return Area::Windows;
    }
    let at = response.rect.center();
    let left = &app.access.left;
    // An area lies in what was left of the window when it began, and not
    // in what was left for the one after it.
    for (i, (area, rect)) in left.iter().enumerate() {
        if rect.contains(at) && !left.get(i + 1).is_some_and(|next| next.1.contains(at)) {
            return *area;
        }
    }
    Area::View
}

/// F6 and Shift+F6: the keys go to the next area of the window.
pub fn go(app: &mut App, ctx: &egui::Context, back: bool) {
    let from = here(app, ctx);
    app.access.keys = true;
    if from == Area::View && !crate::start::shows(app) {
        let views = shown(app);
        let at = views.iter().position(|v| *v == app.active_view).unwrap_or(0);
        let next = if back { at.checked_sub(1) } else { Some(at + 1).filter(|n| *n < views.len()) };
        if let Some(next) = next {
            app.active_view = views[next];
            app.access.in_view = true;
            say(app, view_words(app, app.active_view));
            return;
        }
    }
    app.access.going = Some(Going { to: step(from, back), back, offered: false, tries: 0, frames: 0 });
    ctx.request_repaint();
}

/// A view and what is selected in it, in words.
pub fn view_words(app: &App, index: usize) -> String {
    let view = tr(app.views[index].kind.key());
    let parts = app.doc.parts.len();
    let chosen = match &app.selection[..] {
        [] if parts == 0 => tr("say-empty"),
        [] => trf("say-none-selected", &[&parts]),
        [one] => trf("say-one-selected", &[&app.doc.part(*one).map(|p| p.name.clone()).unwrap_or_default()]),
        many => trf("pie-parts-selected", &[&many.len()]),
    };
    let tool = tr(crate::app::tool_info(app.tool).key);
    format!("{view}. {tool}. {chosen}")
}

/// The keys have come to the view from a panel: say where they are, and
/// how to get out again.
fn arrive(app: &mut App) {
    say(app, format!("{}. {}", view_words(app, app.active_view), tr("say-view-keys")));
}

/// Give a view its name and say what is selected in it. Call it with the
/// response of the whole view.
pub fn view(app: &App, index: usize, response: &egui::Response) {
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, view_words(app, index)));
}

/// The end of a frame: the ring around what has the keys, and the words.
pub fn end(app: &mut App, ctx: &egui::Context) {
    if ctx.plugin_opt::<Spoken>().is_none() {
        ctx.add_plugin(Spoken);
    }
    settle(app, ctx);
    if let Some(going) = &mut app.access.going {
        // An area that is never drawn must not be waited for.
        going.frames += 1;
        if going.frames > 3 {
            app.access.going = None;
        }
    }
    app.access.left = std::mem::take(&mut app.access.now);

    let nr = ctx.cumulative_frame_nr();
    let mut focused = ctx.memory(|m| m.focused());
    let mut response = focused.and_then(|id| ctx.read_response(id));
    // A view that Tab arrives at takes the keys as a view does: letters
    // are tools there, and Tab changes the shape.
    #[cfg(test)]
    let walk = app.access.walk;
    #[cfg(not(test))]
    let walk = false;
    if let Some(r) = response.as_ref().filter(|r| !walk && r.layer_id.order == egui::Order::Background) {
        if let Some(index) = shown(app).into_iter().find(|i| app.view_rects[*i] == r.rect) {
            ctx.memory_mut(|m| m.stop_text_input());
            app.active_view = index;
            app.access.in_view = true;
            arrive(app);
            (focused, response) = (None, None);
        }
    }
    if focused.is_some() {
        app.access.in_view = false;
    }

    // A window that closed gives the keys back to what had them.
    let keys = app.access.keys;
    let back = shared(ctx, |s| {
        let mut back = None;
        s.kept.retain(|k| {
            if k.seen != nr {
                back = k.back.filter(|_| keys);
            }
            k.seen == nr
        });
        back
    });
    if let Some(back) = back.filter(|id| focused.is_none() && ctx.read_response(*id).is_some()) {
        ctx.memory_mut(|m| m.request_focus(back));
        ctx.request_repaint();
    }

    let moved = focused != app.access.focus_before;
    app.access.focus_before = focused;
    if let (true, true, Some(r)) = (moved, keys, &response) {
        shared(ctx, |s| s.moved = Some((nr, r.layer_id, r.rect)));
    }

    let stroke = app.skin.focus_ring();
    if keys {
        if let Some(r) = &response {
            // Around the part of it that is in sight.
            let rect = r.rect.intersect(r.interact_rect.expand(1.0));
            if rect.is_positive() {
                ctx.layer_painter(r.layer_id).rect_stroke(rect.expand(2.0), app.skin.radius + 2.0, stroke, egui::StrokeKind::Outside);
            }
        } else if app.access.in_view && view_has_tab(app, ctx) && !crate::start::shows(app) {
            let rect = app.view_rects[app.active_view];
            ctx.layer_painter(egui::LayerId::background()).rect_stroke(rect.shrink(1.0), 0.0, stroke, egui::StrokeKind::Inside);
        }
    }

    // One line that a screen reader says whenever it changes.
    let said = app.access.said.clone();
    egui::Area::new(Id::unique("access-said")).order(egui::Order::Background).fixed_pos(egui::Pos2::ZERO).interactable(false).show(ctx, |ui| {
        let line = ui.allocate_response(Vec2::ZERO, Sense::hover());
        line.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Status, true, &said));
        ctx.accesskit_node_builder(line.id, |node| node.set_live(egui::accesskit::Live::Polite));
    });
}

/// An unseen stop at an edge of a window that keeps the focus.
fn edge(ui: &mut Ui, id: Id) {
    ui.interact(Rect::from_min_size(ui.next_widget_position(), Vec2::ZERO), id, Sense::focusable_noninteractive());
    ui.ctx().accesskit_node_builder(id, |node| node.set_hidden());
}

/// A dialog, a list or a ring: Tab goes round inside it, it opens with the
/// keys on its first control when it was opened by key, and when it closes
/// they go back to where they were.
pub fn kept<R>(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let ctx = ui.ctx().clone();
    let id = Id::unique(("kept", name));
    let (first, last) = (id.with("first"), id.with("last"));
    // The bar of a window is no control: it is only there to be dragged.
    let bar = ui.layer_id().id.with("__title_click");
    if ctx.read_response(bar).is_some() {
        ctx.accesskit_node_builder(bar, |node| node.set_hidden());
    }
    let nr = ctx.cumulative_frame_nr();
    let (focused, via) = ctx.memory(|m| (m.focused(), m.focused_via()));
    let seen = ui.is_visible() && ui.is_enabled();
    // None, or the edge to go on from: false for the first control.
    let mut wrap = shared(&ctx, |s| {
        let at = s.kept.iter().position(|k| k.id == id).unwrap_or_else(|| {
            s.kept.push(Kept { id, seen: 0, back: None, idle: 0, fresh: false });
            s.kept.len() - 1
        });
        let k = &mut s.kept[at];
        let opened = k.seen + 1 < nr;
        k.seen = nr;
        if opened {
            k.back = focused;
            k.idle = 0;
            k.fresh = s.keys;
        }
        // A window is laid out once unseen before it shows; nothing in it
        // can take the keys until then.
        if k.fresh && seen {
            k.fresh = false;
            s.fresh = nr;
            Some(false)
        } else {
            s.loose_tab
        }
    });
    let at_edge = focused == Some(first) || focused == Some(last);
    if at_edge {
        wrap = Some(via == Some(FocusDirection::Previous));
    }
    // With nothing to stop on, the focus would go round for ever.
    let idle = shared(&ctx, |s| {
        let k = s.kept.iter_mut().find(|k| k.id == id);
        k.map_or(0, |k| {
            k.idle = if at_edge { k.idle.saturating_add(1) } else { 0 };
            k.idle
        })
    });
    if idle > 4 {
        wrap = None;
        ctx.memory_mut(|m| m.stop_text_input());
    }
    if wrap == Some(false) {
        ctx.memory_mut(|m| {
            m.request_focus(first);
            m.move_focus(FocusDirection::Next);
        });
    }
    edge(ui, first);
    let out = add(ui);
    if wrap == Some(true) {
        ctx.memory_mut(|m| {
            m.request_focus(last);
            m.move_focus(FocusDirection::Previous);
        });
    }
    edge(ui, last);
    let layer = ui.layer_id();
    if ctx.memory(|m| m.focused()).and_then(|f| ctx.read_response(f)).is_some_and(|r| r.layer_id == layer) {
        shared(&ctx, |s| s.inside = nr);
    }
    out
}

/// Give the keys to the first control drawn from here on.
pub fn first(ui: &Ui) {
    ui.memory_mut(|m| {
        m.stop_text_input();
        m.move_focus(FocusDirection::Next);
    });
}

/// In a window that has just opened by key: the keys go to the control
/// drawn next, and not to a help button that happens to come first.
pub fn start(ui: &Ui) {
    let nr = ui.ctx().cumulative_frame_nr();
    if shared(ui.ctx(), |s| s.fresh == nr) {
        first(ui);
    }
}

/// The inside of a dialog that can be taller than the window when the
/// interface is large: it scrolls then, and follows the keys.
pub fn tall<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    tall_over(ui, 0.0, add)
}

/// The same, with `under` left free for the buttons below it, which stay
/// in sight.
pub fn tall_over<R>(ui: &mut Ui, under: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    // What is left of the window under the title of the dialog, were the
    // dialog moved all the way up; it moves there by itself when it grows.
    let window = ui.ctx().memory(|m| m.area_rect(ui.layer_id().id));
    let around = window.map_or(150.0, |w| (ui.cursor().top() - w.top()).max(0.0) + (ui.max_rect().left() - w.left()).max(0.0));
    let most = (ui.ctx().content_rect().height() - around - 20.0 - under).max(120.0);
    egui::ScrollArea::vertical()
        .max_height(most)
        .min_scrolled_height(most)
        .show(ui, |ui| {
            let out = add(ui);
            follow(ui);
            out
        })
        .inner
}

/// Whether the last thing used was a key: what opens then takes the keys.
pub fn by_key(ctx: &egui::Context) -> bool {
    shared(ctx, |s| s.keys)
}

/// At the end of a list that scrolls: bring the control that the keys
/// just went to into sight.
pub fn follow(ui: &Ui) {
    let nr = ui.ctx().cumulative_frame_nr();
    let Some((when, layer, rect)) = shared(ui.ctx(), |s| s.moved) else { return };
    if when + 1 < nr || layer != ui.layer_id() || !ui.min_rect().intersects(rect) {
        return;
    }
    if !ui.clip_rect().contains_rect(rect) {
        ui.scroll_to_rect(rect.expand(8.0), None);
    }
}

/// In a list that only shows text, the arrows and Page Up and Page Down
/// scroll it. Call it inside the scrolling part.
pub fn scroll_keys(ui: &Ui) {
    let page = f64::from(ui.clip_rect().height()) * 0.8;
    let by = ui.input(|i| {
        let pressed = |key| if i.key_pressed(key) { 1.0 } else { 0.0 };
        (pressed(Key::ArrowUp) - pressed(Key::ArrowDown)) * 48.0 + (pressed(Key::PageUp) - pressed(Key::PageDown)) * page
    });
    if by != 0.0 {
        ui.scroll_with_delta(Vec2::new(0.0, by as f32));
    }
}

/// Move what is selected one step of the grid: left, right, up or down as
/// the view shows it. Ctrl makes the step a tenth; in the free view Shift
/// goes straight up and down, as it does while dragging.
pub fn nudge(app: &mut App, ctx: &egui::Context, right: f64, up: f64) {
    let (shift, fine) = ctx.input(|i| (i.modifiers.shift, i.modifiers.command || i.modifiers.ctrl));
    let step = app.settings.grid_step.max(0.01) * if fine { 0.1 } else { 1.0 };
    let cam = app.views[app.active_view];
    let (x, y) = cam.axes();
    // Along the axis it is nearest to, so that things stay on the grid.
    let along = |v: DVec3| {
        let a = v.abs();
        if a.x >= a.y && a.x >= a.z { DVec3::X * v.x.signum() } else if a.y >= a.z { DVec3::Y * v.y.signum() } else { DVec3::Z * v.z.signum() }
    };
    let way = if cam.is_flat() {
        along(x) * right + along(y) * up
    } else {
        let flat = |v: DVec3| DVec3::new(v.x, v.y, 0.0);
        let away = flat(-cam.to_eye());
        let away = if away.length() > 0.2 { away } else { flat(y) };
        along(flat(x)) * right + if shift { DVec3::Z } else { along(away) } * up
    } * step;
    if crate::path_edit::editing(app).is_some() {
        crate::path_edit::nudge(app, way, right + up);
        return;
    }
    if app.mode == Mode::Edit {
        if app.edit.selected.is_empty() {
            return;
        }
        // The same as a typed move, with nothing turned or scaled.
        let typed = (app.edit.typed_move, app.edit.typed_turn, app.edit.typed_scale);
        (app.edit.typed_move, app.edit.typed_turn, app.edit.typed_scale) = (way.to_array(), [0.0; 3], [1.0; 3]);
        crate::edit::apply(app, crate::edit::Op::Typed);
        (app.edit.typed_move, app.edit.typed_turn, app.edit.typed_scale) = typed;
        return;
    }
    // The piece that is chosen, as its handles do it.
    if let Some(piece) = crate::pieces::held(app) {
        piece.shift(app, way);
        if let Some([x, y, z]) = app.doc.part(piece.id).and_then(|p| gp_kernel::pieces::place(&p.shape, &piece.path)) {
            say(app, format!("X {x:.2}  Y {y:.2}  Z {z:.2}"));
        }
        return;
    }
    // As a drag does it: attached parts and the joints go along.
    let ids = crate::viewport::with_attached(app);
    let parts: Vec<_> = ids.iter().filter_map(|id| app.doc.part(*id).filter(|p| !p.locked).map(|p| (*id, p.transform.pos, crate::viewport::above(app, &ids, *id)))).collect();
    let joints: Vec<_> = app.doc.joints.iter().filter(|j| parts.iter().any(|p| p.0 == j.part)).map(|j| (j.id, j.origin, crate::viewport::above(app, &ids, j.part))).collect();
    crate::viewport::shift_parts(app, &parts, &joints, way);
    for (id, ..) in &parts {
        if let Some(part) = app.doc.part_mut(*id) {
            // No dust from adding tenths.
            part.transform.pos = part.transform.pos.map(|v| (v * 1e6).round() / 1e6);
        }
    }
    let at = app.selection.iter().find_map(|id| app.doc.part(*id).filter(|p| !p.locked)).map(|p| p.transform.pos);
    if let Some([x, y, z]) = at {
        say(app, format!("X {x:.2}  Y {y:.2}  Z {z:.2}"));
    }
}

/// Select the part after the selected one, or before it, in the order of
/// the list of parts.
pub fn select_next(app: &mut App, back: bool) {
    let list: Vec<_> = app.doc.parts.iter().filter(|p| p.visible && !p.locked).map(|p| (p.id, p.name.clone())).collect();
    if list.is_empty() {
        return;
    }
    let at = app.selection.last().and_then(|id| list.iter().position(|p| p.0 == *id));
    let next = match (at, back) {
        (Some(at), false) => (at + 1) % list.len(),
        (Some(at), true) => (at + list.len() - 1) % list.len(),
        (None, false) => 0,
        (None, true) => list.len() - 1,
    };
    app.selection = vec![list[next].0];
    say(app, trf("say-part", &[&list[next].1, &(next + 1), &list.len()]));
}

/// Enter with a tool that draws, and nothing begun: a shape of the usual
/// size in the middle of the view, with its sizes open for typing.
pub fn draw_here(app: &mut App) -> bool {
    if app.draft != Draft::None || app.mode == Mode::Edit {
        return false;
    }
    let index = app.active_view;
    let (cam, rect) = (app.views[index], app.view_rects[index]);
    let at = rect.center();
    // On the plate, where the middle of the view looks at it.
    let (from, way) = cam.ray(rect, at);
    let on_plate = crate::camera::ray_plane(from, way, DVec3::ZERO, DVec3::Z).filter(|p| p.length() < 10_000.0).unwrap_or(cam.target);
    let middle = app.snap_point(DVec3::new(on_plate.x, on_plate.y, 0.0), false);
    let p = &app.settings.params;
    let (half, sizes): (DVec3, &[crate::typing::Size]) = match app.tool {
        Tool::Box | Tool::Rect => (DVec3::new(p.size[0], p.size[1], 0.0) / 2.0, &[crate::typing::Size::Width, crate::typing::Size::Depth, crate::typing::Size::Height]),
        Tool::Ellipsoid => (DVec3::new(p.radii[0], p.radii[1], 0.0), &[crate::typing::Size::Width, crate::typing::Size::Depth, crate::typing::Size::Height]),
        Tool::Sphere => (DVec3::new(p.radius, 0.0, 0.0), &[crate::typing::Size::Diameter]),
        Tool::Circle | Tool::Cylinder | Tool::Cone | Tool::Pyramid | Tool::Prism => (DVec3::new(p.radius, 0.0, 0.0), &[crate::typing::Size::Diameter, crate::typing::Size::Height]),
        Tool::Wall | Tool::Polygon | Tool::Pen => {
            // The first corner; a typed length and angle give the next.
            app.draft_turn = gp_kernel::glam::DQuat::IDENTITY;
            app.draft = Draft::Points { pts: vec![gp_kernel::paths::Knot::corner(middle)], cur: middle };
            app.typing.next_corner();
            app.typing.at = Some((index, at));
            return true;
        }
        Tool::Text => {
            app.place(Tool::Text, middle);
            return true;
        }
        Tool::Select | Tool::Lasso | Tool::Measure => return false,
    };
    app.draft_turn = gp_kernel::glam::DQuat::IDENTITY;
    app.typing.next_corner();
    app.typing.at = Some((index, at));
    let by_corners = crate::viewport::by_corners(app.tool);
    let (start, cur) = if by_corners { (middle - half, middle + half) } else { (middle, middle + half) };
    app.draft = Draft::Footprint { start, cur };
    crate::viewport::finish_footprint(app, at, &cam, rect);
    // Every size stands as typed, so that the pointer does not change it;
    // the first one is lit.
    for size in sizes {
        let value = crate::typing::value(app, *size);
        crate::typing::fix(app, *size, value);
    }
    crate::typing::light(app, sizes[0]);
    true
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use egui::accesskit::{Action, Node};
    use serde_json::json;

    /// The whole window without a screen: frames are drawn as `main.rs`
    /// draws them, at a given size, with the keys that are pressed.
    pub struct Bench {
        pub app: App,
        pub ctx: egui::Context,
        pub size: Vec2,
        time: f64,
        /// When the window wants to be drawn again.
        pub rests: std::time::Duration,
    }

    impl Bench {
        pub fn new(name: &str) -> Bench {
            let (mut app, ctx) = crate::command::tests::app(name);
            // No other program is asked or listened to.
            app.settings.accept_files = false;
            app.gpu_ok = true;
            ctx.enable_accesskit();
            Bench { app, ctx, size: Vec2::new(1440.0, 900.0), time: 0.0, rests: std::time::Duration::ZERO }
        }

        /// One frame; what a screen reader is told about it.
        pub fn frame(&mut self, events: Vec<Event>) -> Nodes {
            self.time += 0.1;
            let mut input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, self.size)), time: Some(self.time), focused: true, events, ..Default::default() };
            eframe::App::raw_input_hook(&mut self.app, &self.ctx, &mut input);
            let mut frame = eframe::Frame::_new_kittest();
            let app = &mut self.app;
            let mut out = self.ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut frame));
            out.textures_delta.clear();
            self.rests = out.viewport_output.get(&egui::ViewportId::ROOT).map_or(std::time::Duration::MAX, |v| v.repaint_delay);
            out.platform_output.accesskit_update.take().map(|u| u.nodes).unwrap_or_default()
        }

        pub fn press(&mut self, modifiers: egui::Modifiers, key: Key) -> Nodes {
            let event = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
            self.frame(vec![Event::ModifiersChanged(modifiers), event(true), event(false)])
        }

        /// Frames until the window has settled.
        pub fn settle(&mut self) -> Nodes {
            self.frame(Vec::new());
            self.frame(Vec::new());
            self.frame(Vec::new())
        }

        pub fn boxes(&mut self, count: usize) {
            for i in 0..count {
                self.app.run_command("add_box", json!({"width": 10, "depth": 10, "height": 10, "position": [i * 20, 0, 0]})).unwrap();
            }
            self.app.selection.clear();
        }

        /// The name of what has the keys, as it is said.
        pub fn focused(&self, nodes: &Nodes) -> Option<String> {
            let id = self.ctx.memory(|m| m.focused())?.accesskit_id();
            nodes.iter().find(|n| n.0 == id).map(|n| n.1.label().unwrap_or_default().to_owned())
        }
    }

    fn named(node: &Node) -> bool {
        let said = |t: Option<&str>| t.is_some_and(|t| t.chars().any(char::is_alphanumeric));
        said(node.label()) || said(node.placeholder()) || !node.labelled_by().is_empty()
    }

    /// The controls that Tab stops on and that say nothing: which one,
    /// where, what kind, and the icon if that is all they show.
    fn nameless(bench: &Bench, nodes: &Nodes) -> Vec<(egui::accesskit::NodeId, String)> {
        let screen = Rect::from_min_size(egui::Pos2::ZERO, bench.size);
        let mut parent = std::collections::HashMap::new();
        for (id, node) in nodes {
            for child in node.children() {
                parent.insert(*child, *id);
            }
        }
        let chain = |mut id: egui::accesskit::NodeId| {
            let mut chain = Vec::new();
            while let Some(up) = parent.get(&id) {
                chain.push(*up);
                id = *up;
            }
            chain
        };
        // Where a control is, if all of it is in the window.
        let seen = |node: &Node| {
            let b = node.bounds()?;
            let rect = Rect::from_min_max(egui::pos2(b.x0 as f32, b.y0 as f32), egui::pos2(b.x1 as f32, b.y1 as f32));
            (rect.is_positive() && screen.contains_rect(rect)).then(|| rect.center())
        };
        let mut found = Vec::new();
        for (id, node) in nodes {
            if !node.supports_action(Action::Focus) || node.is_hidden() || named(node) {
                continue;
            }
            // What is scrolled out of sight still belongs to its panel:
            // the nearest thing around it that is in sight says which.
            let mut at = seen(node);
            let mut up = *id;
            while at.is_none() {
                // The window itself is around everything and says nothing.
                let Some(above) = parent.get(&up).filter(|above| parent.contains_key(above)) else { break };
                up = *above;
                at = nodes.iter().filter(|n| chain(n.0).contains(&up)).find_map(|n| seen(&n.1));
            }
            let left = &bench.app.access.left;
            let area = at.and_then(|at| left.iter().enumerate().find(|(i, (_, rect))| rect.contains(at) && !left.get(i + 1).is_some_and(|next| next.1.contains(at))));
            let area = match area.map(|(_, a)| a.0) {
                Some(Area::Menu) => "menu",
                Some(Area::Bars(_)) => "bar",
                Some(Area::Cards(_)) => "panel",
                Some(Area::Tabs) => "tabs",
                Some(Area::View) => "view",
                Some(Area::Status) => "status",
                Some(Area::Windows) => "window",
                None => "out of sight",
            };
            found.push((*id, format!("{area}: {:?} {}", node.role(), node.author_id().unwrap_or_default()).trim_end().to_owned()));
        }
        found
    }

    fn icon_id(glyph: &str) -> String {
        format!("icon-{:x}", glyph.chars().next().map_or(0, u32::from))
    }

    /// Everything that can be open is closed again.
    fn tidy(bench: &mut Bench) {
        let app = &mut bench.app;
        if app.mode == Mode::Edit {
            app.toggle_mode();
        }
        crate::forms::close(app);
        app.settings_form.open = false;
        app.library.open = false;
        app.export_form = None;
        crate::outline::close(app);
        (app.show_steps, app.variables.open) = (false, false);
        (app.show_about, app.show_shortcuts, app.licence.open) = (false, false, false);
        app.coffee = Default::default();
        (app.command.open, app.command.form) = (false, None);
        (app.pie, app.flyout, app.confirm_discard) = (None, None, None);
        crate::flow::go(app, crate::flow::Step::Build);
        // The start screen and the guided part came in a project of their own.
        while app.tabs.len() > 1 {
            let last = app.tabs.len() - 1;
            app.close_tab(last);
        }
        app.selection.clear();
        app.set_tool(Tool::Select);
    }

    fn select(bench: &mut Bench, count: usize) {
        bench.app.selection = bench.app.doc.parts.iter().take(count).map(|p| p.id).collect();
    }

    /// The window as it stands, in the states that show different controls.
    const PLAIN: &[(&str, fn(&mut Bench))] = &[
        ("nothing selected", |_| {}),
        ("one selected", |b| select(b, 1)),
        ("two selected", |b| select(b, 2)),
        ("several selected", |b| select(b, 3)),
        ("edit shape", |b| {
            select(b, 1);
            b.app.toggle_mode();
        }),
        ("box tool", |b| b.app.set_tool(Tool::Box)),
        ("wall tool", |b| b.app.set_tool(Tool::Wall)),
        ("text tool", |b| b.app.set_tool(Tool::Text)),
        ("measure tool", |b| b.app.set_tool(Tool::Measure)),
        ("joints and links", |b| {
            if b.app.doc.joints.is_empty() {
                b.app.run_command("add_planetary_gears", json!({"module": 1.5, "sun_teeth": 12, "planet_teeth": 18, "position": [0, 60, 0]})).unwrap();
            }
            let moving = b.app.doc.joints[0].part;
            b.app.selection = vec![moving];
        }),
    ];

    /// What opens over the window or in a panel of its own. All of these
    /// are drawn by files that this test answers for; nothing is excused.
    const OVER: &[(&str, fn(&mut Bench))] = &[
        ("print", |b| crate::print::open(&mut b.app)),
        ("test", |b| crate::flow::go(&mut b.app, crate::flow::Step::Test)),
        ("materials", |b| {
            select(b, 1);
            crate::flow::go(&mut b.app, crate::flow::Step::Materials);
        }),
        ("settings", |b| crate::settings::open(&mut b.app)),
        ("settings, drawing", |b| crate::settings::open_at(&mut b.app, "drawing")),
        ("settings, printer", |b| crate::settings::open_at(&mut b.app, "printer")),
        ("settings, keys", |b| crate::settings::open_at(&mut b.app, "keys")),
        ("settings, files", |b| crate::settings::open_at(&mut b.app, "files")),
        ("settings, apps", |b| crate::settings::open_at(&mut b.app, "apps")),
        ("library", |b| crate::library::open(&mut b.app, "library-gears")),
        ("export", |b| {
            select(b, 1);
            crate::exporting::open(&mut b.app);
        }),
        ("steps", |b| {
            b.app.run_command("add_box", json!({"width": 10, "depth": 10, "height": 10})).unwrap();
            b.frame(Vec::new());
            b.app.show_steps = true;
        }),
        ("variables", |b| {
            b.app.run_command("set_variable", json!({"name": "wall", "value": "2"})).unwrap();
            b.app.run_command("save_variant", json!({"name": "thin"})).unwrap();
            b.app.variables.open = true;
        }),
        ("outline", |b| {
            let made = b.app.run_command("add_extrusion", json!({"rect": [40, 30], "corner_radius": 4, "height": 5})).unwrap();
            b.app.selection = vec![made["id"].as_u64().unwrap()];
            crate::outline::open(&mut b.app);
            b.app.outline.chosen = vec![crate::outline::Thing::Line(0)];
            assert!(b.app.outline.of.is_some());
        }),
        ("search", |b| crate::command::toggle(&mut b.app)),
        ("command form", |b| crate::command::open_form(&mut b.app, "add_box", &json!({}))),
        ("about", |b| b.app.show_about = true),
        ("welcome card", |b| crate::coffee::pretend(&mut b.app, "card")),
        ("coffee cup", |b| crate::coffee::pretend(&mut b.app, "cup")),
        ("licence", |b| crate::licence::pretend(&mut b.app, "")),
        ("licence, held", |b| crate::licence::pretend(&mut b.app, "held")),
        ("key list", |b| b.app.show_shortcuts = true),
        ("ring", |b| {
            let ctx = b.ctx.clone();
            crate::pie::open_by_key(&mut b.app, &ctx);
        }),
        ("ring, one selected", |b| {
            select(b, 1);
            let ctx = b.ctx.clone();
            crate::pie::open_by_key(&mut b.app, &ctx);
        }),
        ("solids flyout", |b| b.app.flyout = Some("solid")),
        ("combine flyout", |b| b.app.flyout = Some("combine")),
        ("start screen", |b| {
            crate::start::call(&mut b.app);
            assert!(crate::start::shows(&b.app));
        }),
        ("a lesson", |b| crate::start::begin_guide(&mut b.app)),
        ("list of lessons", |b| crate::tutor::open_list(&mut b.app)),
        ("unsaved question", |b| {
            let ctx = b.ctx.clone();
            b.app.guarded(crate::app::Pending::Quit, &ctx);
            assert!(b.app.confirm_discard.is_some());
        }),
    ];

    /// Controls that are known to have no name yet. Both lists are empty
    /// and are meant to stay so: a line is only for work that is still
    /// going on in another file, and says which. A button gets its name
    /// with `access::tip(response, name)`.
    ///
    /// Buttons that show only an icon, wherever they stand: the icon, as
    /// in `egui_phosphor::regular::X`, and the file.
    const EXCUSED_ICONS: &[(&str, &str)] = &[];
    /// Other controls in the window itself: "where: kind" as the test
    /// prints it, and the file.
    const EXCUSED_PLACES: &[(&str, &str)] = &[];

    #[test]
    fn controls_that_look_alike_say_what_they_belong_to() {
        let mut bench = Bench::new("alike");
        bench.boxes(3);
        let mut wrong = Vec::new();
        let nothing: fn(&mut Bench) = |_| {};
        let scenes = PLAIN.iter().chain(OVER).map(|(scene, set)| ((*scene).to_owned(), *set, None));
        let forms = crate::forms_table::SPECS.iter().map(|s| s.key).chain(crate::library::THINGS.iter().map(|t| t.key));
        for (scene, set, form) in scenes.chain(forms.map(|key| (format!("form {key}"), nothing, Some(key)))) {
            tidy(&mut bench);
            set(&mut bench);
            if let Some(key) = form {
                select(&mut bench, 2);
                crate::forms::open(&mut bench.app, key);
            }
            let nodes = bench.settle();
            let parent: std::collections::HashMap<_, _> = nodes.iter().flat_map(|(id, n)| n.children().iter().map(|c| (*c, *id))).collect();
            let inside = |mut id: egui::accesskit::NodeId| {
                while let Some(up) = parent.get(&id) {
                    id = *up;
                    if nodes.iter().any(|(i, n)| *i == id && n.label().is_some()) {
                        break;
                    }
                }
                id
            };
            let mut names = std::collections::HashMap::new();
            for (id, n) in nodes.iter().filter(|(_, n)| n.supports_action(Action::Focus) && !n.is_hidden()) {
                *names.entry((inside(*id), format!("{:?}", n.role()), n.label().unwrap_or_default().to_owned())).or_insert(0) += 1;
            }
            // Parts with the same name cannot be told apart by it.
            let tabs = bench.app.tabs.iter().map(|_| "Untitled");
            let twice: std::collections::HashSet<&str> = tabs.chain(bench.app.doc.parts.iter().enumerate().filter(|(i, p)| bench.app.doc.parts[..*i].iter().any(|q| q.name == p.name)).map(|(_, p)| p.name.as_str())).collect();
            wrong.extend(names.into_iter().filter(|((_, _, name), n)| *n > 1 && !name.is_empty() && !twice.iter().any(|t| name.contains(t))).map(|((_, role, name), n)| format!("{scene}: {n} × {role} “{name}”")));
            for (_, n) in &nodes {
                if n.role() == egui::accesskit::Role::Pane {
                    assert!(n.label().is_some() && n.bounds().is_some(), "{scene}: an area without a name or a place");
                }
            }
        }
        wrong.sort();
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// A window of 1440 × 900 at 200 %: the button that does the thing is
    /// seen without scrolling, in every form and in the export window.
    #[test]
    fn what_does_the_thing_is_in_sight_in_a_low_window() {
        let mut bench = Bench::new("low");
        bench.size = Vec2::new(720.0, 450.0);
        bench.boxes(2);
        let mut wrong = Vec::new();
        let forms = crate::forms_table::SPECS.iter().map(|s| (s.key, s.button));
        for (key, button) in forms.chain([("add-gear", "gear-add-pair"), ("print-strength", "stress-run"), ("", "file-export")]) {
            tidy(&mut bench);
            select(&mut bench, 2);
            if key.is_empty() {
                crate::exporting::open(&mut bench.app);
            } else {
                crate::forms::open(&mut bench.app, key);
            }
            bench.settle();
            let nodes = bench.settle();
            if button.is_empty() {
                continue;
            }
            let name = tr(button);
            let low = nodes.iter().filter(|(_, n)| n.role() == egui::accesskit::Role::Button && n.label() == Some(name.as_str())).filter_map(|(_, n)| n.bounds()).map(|b| b.y1).fold(f64::NAN, f64::min);
            // Above the status bar.
            if !(low <= 450.0 - 28.0 || key.is_empty() && low <= 450.0) {
                wrong.push(format!("{key}: “{name}” ends at {low}"));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn every_control_has_a_name() {
        let mut bench = Bench::new("names");
        bench.boxes(3);
        let icons: Vec<String> = EXCUSED_ICONS.iter().map(|(glyph, _)| icon_id(glyph)).collect();
        let by_icon = |what: &str| icons.iter().any(|icon| what.ends_with(icon.as_str()));
        let mut wrong = Vec::new();
        for size in [Vec2::new(1440.0, 900.0), Vec2::new(720.0, 450.0)] {
            bench.size = size;
            // What is unnamed in the window itself is not counted again
            // for every dialog that opens over it.
            let mut below = std::collections::HashSet::new();
            let mut known = std::collections::HashSet::new();
            for (scene, set) in PLAIN {
                tidy(&mut bench);
                set(&mut bench);
                let nodes = bench.settle();
                assert!(nodes.len() > 20, "{scene}: nothing is said at all");
                known.extend(nodes.iter().map(|n| n.0));
                for (id, what) in nameless(&bench, &nodes) {
                    below.insert(id);
                    if !by_icon(&what) && !EXCUSED_PLACES.iter().any(|(place, _)| *place == what) {
                        wrong.push(what);
                    }
                }
            }
            let nothing: fn(&mut Bench) = |_| {};
            let forms = crate::forms_table::SPECS.iter().map(|s| s.key).chain(crate::library::THINGS.iter().map(|t| t.key));
            let over = OVER.iter().map(|(scene, set)| ((*scene).to_owned(), *set, None)).chain(forms.map(|key| (format!("form {key}"), nothing, Some(key))));
            for (scene, set, form) in over {
                tidy(&mut bench);
                set(&mut bench);
                if let Some(key) = form {
                    select(&mut bench, 2);
                    crate::forms::open(&mut bench.app, key);
                    assert!(bench.app.form.is_some(), "{scene} does not open");
                }
                let nodes = bench.settle();
                assert!(nodes.iter().any(|n| n.1.supports_action(Action::Focus) && !known.contains(&n.0)), "{scene}: nothing new to stop on, did it open?");
                for (id, what) in nameless(&bench, &nodes) {
                    // A panel that opens brings its grip with it.
                    if !below.contains(&id) && !by_icon(&what) {
                        wrong.push(format!("{scene}: {what}"));
                    }
                }
            }
        }
        wrong.sort();
        wrong.dedup();
        assert!(wrong.is_empty(), "Tab stops on these and a screen reader has nothing to say (where: kind, icon by its number):\n{}", wrong.join("\n"));
    }

    const NONE: egui::Modifiers = egui::Modifiers::NONE;

    fn focus(bench: &Bench) -> Option<Id> {
        bench.ctx.memory(|m| m.focused())
    }

    /// Whether the keys are on a control of a window that lies over the rest.
    fn over(bench: &Bench) -> bool {
        focus(bench).and_then(|id| bench.ctx.read_response(id)).is_some_and(|r| r.layer_id.order != egui::Order::Background)
    }

    fn first_at(bench: &Bench) -> [f64; 3] {
        bench.app.doc.parts[0].transform.pos
    }

    #[test]
    fn tab_changes_the_shape_in_a_view_and_f6_goes_through_the_window() {
        let mut bench = Bench::new("areas");
        bench.boxes(1);
        select(&mut bench, 1);
        bench.settle();
        bench.press(NONE, Key::Tab);
        assert!(bench.app.mode == Mode::Edit, "Tab in a view edits the shape");
        bench.press(NONE, Key::Tab);
        assert!(bench.app.mode == Mode::Object);
        assert_eq!(focus(&bench), None, "Tab does not leave the view");

        let mut seen = Vec::new();
        for _ in 0..ORDER.len() + 2 {
            bench.press(NONE, Key::F6);
            bench.settle();
            if focus(&bench).is_none() {
                break;
            }
            seen.push(here(&bench.app, &bench.ctx));
        }
        assert_eq!(focus(&bench), None, "F6 comes back to the view: {seen:?}");
        assert!(bench.app.access.in_view);
        for area in [Area::Cards(Place::Right), Area::Status, Area::Menu, Area::Bars(Place::Top), Area::Tabs, Area::Bars(Place::Left)] {
            assert!(seen.contains(&area), "F6 does not stop in {area:?}: {seen:?}");
        }
        let mut twice = seen.clone();
        twice.dedup();
        assert_eq!(twice.len(), seen.len(), "F6 stops twice in one area: {seen:?}");
        // And the other way round, to the last one first.
        bench.press(egui::Modifiers::SHIFT, Key::F6);
        bench.settle();
        assert_eq!(Some(here(&bench.app, &bench.ctx)), seen.last().copied());
        // Every stop says what it is.
        let nodes = bench.settle();
        assert!(bench.focused(&nodes).is_some_and(|name| !name.is_empty()));
    }

    #[test]
    fn keys_on_a_control_do_not_reach_the_view() {
        let mut bench = Bench::new("on-a-control");
        bench.boxes(2);
        select(&mut bench, 1);
        bench.settle();
        bench.press(NONE, Key::F6);
        bench.settle();
        assert!(focus(&bench).is_some());
        let (four, tool, at) = (bench.app.settings.four_views, bench.app.tool, first_at(&bench));
        // Space and Enter press the control, letters and arrows are its own.
        for key in [Key::B, Key::ArrowRight, Key::PageDown, Key::Delete] {
            bench.press(NONE, key);
        }
        assert_eq!(bench.app.tool, tool, "a letter chose a tool from a control");
        assert_eq!(first_at(&bench), at, "an arrow moved the part from a control");
        assert_eq!(bench.app.doc.parts.len(), 2);
        assert_eq!(bench.app.selection.len(), 1);
        bench.press(NONE, Key::F6);
        bench.settle();
        bench.press(NONE, Key::Space);
        assert_eq!(bench.app.settings.four_views, four, "Space on a control also changed the views");
        // Esc goes back to the view and leaves the selection alone.
        bench.press(NONE, Key::Escape);
        bench.settle();
        assert_eq!(focus(&bench), None);
        assert_eq!(bench.app.selection.len(), 1, "Esc on a control also cleared the selection");
        bench.press(NONE, Key::Escape);
        assert!(bench.app.selection.is_empty());
    }

    #[test]
    fn a_window_keeps_the_keys_and_gives_them_back() {
        let mut bench = Bench::new("kept");
        bench.settle();
        bench.press(NONE, Key::F6);
        bench.settle();
        let before = focus(&bench);
        assert!(before.is_some() && !over(&bench));
        bench.press(egui::Modifiers::COMMAND, Key::Comma);
        bench.settle();
        assert!(bench.app.settings_form.open);
        assert!(over(&bench), "Settings opens with the keys on its first control");
        let first = focus(&bench);
        let mut stops = std::collections::HashSet::new();
        for _ in 0..200 {
            bench.press(NONE, Key::Tab);
            bench.frame(Vec::new());
            assert!(over(&bench), "Tab left the window after {} stops", stops.len());
            if !stops.insert(focus(&bench)) && focus(&bench) == first {
                break;
            }
        }
        assert!(stops.len() > 5 && stops.contains(&first), "Tab goes round in the window: {} stops", stops.len());
        bench.press(egui::Modifiers::SHIFT, Key::Tab);
        bench.frame(Vec::new());
        assert!(over(&bench));
        bench.press(NONE, Key::Escape);
        bench.settle();
        assert!(!bench.app.settings_form.open, "Esc closes the window");
        assert_eq!(focus(&bench), before, "and the keys are back where they were");
    }

    #[test]
    fn arrows_move_what_is_selected_and_page_keys_go_through_the_parts() {
        let mut bench = Bench::new("nudge");
        bench.boxes(3);
        bench.settle();
        let step = bench.app.settings.grid_step;
        bench.press(NONE, Key::PageDown);
        assert_eq!(bench.app.selection, vec![bench.app.doc.parts[0].id]);
        bench.press(NONE, Key::PageDown);
        assert_eq!(bench.app.selection, vec![bench.app.doc.parts[1].id]);
        bench.press(NONE, Key::PageUp);
        bench.press(NONE, Key::PageUp);
        assert_eq!(bench.app.selection, vec![bench.app.doc.parts[2].id], "it goes round");
        bench.press(NONE, Key::PageDown);
        let from = first_at(&bench);
        let moved = |bench: &Bench| {
            let at = first_at(bench);
            [at[0] - from[0], at[1] - from[1], at[2] - from[2]]
        };
        // The view from above: right is +X, up is +Y.
        bench.app.views[bench.app.active_view] = crate::camera::Camera::new(crate::camera::ViewKind::Top);
        bench.press(NONE, Key::ArrowRight);
        assert_eq!(moved(&bench), [step, 0.0, 0.0]);
        bench.press(NONE, Key::ArrowUp);
        assert_eq!(moved(&bench), [step, step, 0.0]);
        bench.press(egui::Modifiers::COMMAND, Key::ArrowLeft);
        assert!((moved(&bench)[0] - step * 0.9).abs() < 1e-9, "Ctrl moves by a tenth");
        // Each press is one step back.
        for _ in 0..3 {
            bench.frame(Vec::new());
            bench.press(egui::Modifiers::COMMAND, Key::Z);
        }
        assert_eq!(moved(&bench), [0.0; 3]);
        // With a piece of a combined part chosen, it is the piece that goes.
        bench.app.selection = bench.app.doc.parts.iter().map(|p| p.id).collect();
        bench.app.combine(gp_kernel::mesh::BoolOp::Add);
        let (id, whole) = (bench.app.selection[0], first_at(&bench));
        bench.app.pieces.choose(id, vec![1]);
        bench.settle();
        let at = |bench: &Bench| gp_kernel::pieces::place(&bench.app.doc.part(id).unwrap().shape, &[1]).unwrap();
        let from = at(&bench);
        bench.press(NONE, Key::ArrowUp);
        assert_eq!((at(&bench), first_at(&bench)), ([from[0], from[1] + step, from[2]], whole));
    }

    #[test]
    fn a_handle_beside_the_part_is_taken_hold_of_also_by_a_quick_hand() {
        let mut bench = Bench::new("quick");
        bench.app.settings.four_views = false;
        bench.boxes(1);
        bench.app.selection = vec![bench.app.doc.parts[0].id];
        bench.app.views[0].distance = 900.0;
        bench.settle();
        bench.settle();
        let alt = egui::Modifiers::ALT;
        let hold = |bench: &mut Bench, from: egui::Pos2, to: egui::Pos2| {
            bench.frame(vec![Event::PointerMoved(from)]);
            bench.frame(vec![Event::ModifiersChanged(alt), button(from, true)]);
            for i in 1..=3 {
                bench.frame(vec![Event::ModifiersChanged(alt), Event::PointerMoved(from + (to - from) * i as f32 / 3.0)]);
            }
            bench.frame(vec![Event::ModifiersChanged(alt), button(to, false)]);
            bench.frame(vec![Event::ModifiersChanged(NONE)]);
            bench.settle();
        };
        // The arrow is longer than the part, which is small here.
        let from = crate::viewport::handle_point(&bench.app, "move", 0).unwrap();
        let eye = bench.app.views[0].yaw;
        let middle = crate::viewport::handle_point(&bench.app, "scale", 3).unwrap();
        hold(&mut bench, from, from + (from - middle).normalized() * 120.0 + egui::vec2(0.0, -12.0));
        assert_eq!((bench.app.doc.parts.len(), bench.app.views[0].yaw), (2, eye), "a copy, and the view stays");
        let at = |bench: &Bench, i: usize| bench.app.doc.parts[i].transform.pos;
        let (old, new) = (at(&bench, 0), at(&bench, 1));
        assert!(old == [0.0; 3] && new[0] > 1.0 && new[1] == 0.0, "{old:?} {new:?}");
        // A click without a drag leaves no twin where the part is.
        bench.app.selection = vec![bench.app.doc.parts[0].id];
        bench.settle();
        let from = crate::viewport::handle_point(&bench.app, "move", 0).unwrap();
        hold(&mut bench, from, from + egui::vec2(0.5, 0.0));
        assert_eq!(bench.app.doc.parts.len(), 2);
        // Beside everything it still turns the view.
        let empty = bench.app.view_rects[0].left_top() + egui::vec2(160.0, 160.0);
        hold(&mut bench, empty, empty + egui::vec2(90.0, 0.0));
        assert!(bench.app.views[0].yaw != eye, "{empty:?}");
        assert_eq!(bench.app.doc.parts.len(), 2);
    }

    /// Where the first number field with this in its name is.
    fn number_named(nodes: &Nodes, name: &str) -> egui::Pos2 {
        let found = nodes.iter().find(|(_, n)| n.role() == egui::accesskit::Role::SpinButton && n.label().is_some_and(|l| l.starts_with(name)));
        let all: Vec<_> = nodes.iter().filter(|(_, n)| n.role() == egui::accesskit::Role::SpinButton).map(|(_, n)| n.label().map(str::to_owned)).collect();
        let at = found.unwrap_or_else(|| panic!("no {name} among {all:?}")).1.bounds().unwrap();
        egui::pos2(((at.x0 + at.x1) / 2.0) as f32, ((at.y0 + at.y1) / 2.0) as f32)
    }

    fn button(at: egui::Pos2, pressed: bool) -> Event {
        Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: NONE }
    }

    fn click(bench: &mut Bench, at: egui::Pos2) {
        bench.frame(vec![Event::PointerMoved(at)]);
        bench.frame(vec![button(at, true)]);
        bench.frame(vec![button(at, false)]);
        bench.frame(Vec::new());
    }

    fn widths(bench: &Bench) -> Vec<f64> {
        let width = |p: &gp_kernel::scene::Part| match &p.shape {
            gp_kernel::shape::Shape::Box { size } => size[0],
            _ => 0.0,
        };
        bench.app.doc.parts.iter().map(width).collect()
    }

    #[test]
    fn what_is_being_typed_stays_in_its_own_project() {
        let mut bench = Bench::new("two-projects");
        bench.boxes(2);
        bench.settle();
        bench.app.new_tab(Default::default(), None);
        bench.boxes(2);
        let ids: Vec<_> = bench.app.doc.parts.iter().map(|p| p.id).collect();
        bench.app.selection = vec![ids[0]];
        bench.settle();
        bench.app.switch_tab(0);
        assert_eq!(ids, bench.app.doc.parts.iter().map(|p| p.id).collect::<Vec<_>>(), "both number their parts alike");
        bench.app.selection = vec![ids[0]];
        bench.settle();
        let names = |bench: &Bench| bench.app.doc.parts.iter().map(|p| p.name.clone()).collect::<Vec<_>>();
        let (first, wide) = (names(&bench), widths(&bench));
        // A name half typed in the list.
        crate::panels::start_rename(&mut bench.app);
        bench.settle();
        bench.frame(vec![Event::Text("wrong".into())]);
        bench.press(egui::Modifiers::CTRL, Key::Tab);
        assert_eq!(bench.app.active_tab, 1);
        bench.settle();
        bench.press(NONE, Key::Enter);
        bench.settle();
        assert_eq!(names(&bench), first);
        // A number half typed in Properties.
        bench.app.switch_tab(0);
        let nodes = bench.settle();
        click(&mut bench, number_named(&nodes, "Width"));
        bench.frame(vec![Event::Text("77".into())]);
        bench.press(egui::Modifiers::CTRL, Key::Tab);
        bench.settle();
        bench.press(NONE, Key::Enter);
        bench.settle();
        assert_eq!(widths(&bench), wide);
    }

    #[test]
    fn a_dash_takes_every_typed_number_and_no_drag() {
        let mut bench = Bench::new("dash");
        for width in [10, 11, 12] {
            bench.app.run_command("add_box", json!({"width": width, "depth": 10, "height": 10})).unwrap();
        }
        bench.app.selection = bench.app.doc.parts.iter().map(|p| p.id).collect();
        let nodes = bench.settle();
        let at = number_named(&nodes, "Width");
        bench.frame(vec![Event::PointerMoved(at)]);
        bench.frame(vec![button(at, true)]);
        for step in 1..5 {
            bench.frame(vec![Event::PointerMoved(at + Vec2::new(step as f32 * 12.0, 0.0))]);
        }
        bench.frame(vec![button(at + Vec2::new(48.0, 0.0), false)]);
        bench.settle();
        assert_eq!(widths(&bench), [10.0, 11.0, 12.0], "a drag leaves them as they are");
        // The first part has this width already; the others get it too.
        click(&mut bench, at);
        bench.press(egui::Modifiers::COMMAND, Key::A);
        bench.frame(vec![Event::Text("10".into())]);
        bench.press(NONE, Key::Enter);
        bench.settle();
        assert_eq!(widths(&bench), [10.0; 3]);
        bench.app.undo();
        assert_eq!(widths(&bench), [10.0, 11.0, 12.0], "in one step");
    }

    #[test]
    fn openings_for_plugs_are_cut_from_the_properties_of_the_board() {
        let mut bench = Bench::new("plugs");
        bench.app.run_command("add_enclosure", json!({"device": "raspberry-pi-4b", "assembled": true, "wall": 3, "plug_room": false})).unwrap();
        let board = bench.app.doc.parts.iter().find(|p| p.shape.is_bought()).unwrap().id;
        bench.app.selection = vec![board];
        // Where the control with this name is, and whether it can be used.
        let find = |bench: &mut Bench, name: &str| {
            let nodes = bench.settle();
            let node = nodes.iter().find(|(_, n)| n.label().is_some_and(|l| l.ends_with(name)) && n.bounds().is_some() && n.role() != egui::accesskit::Role::Label);
            let (_, n) = node.unwrap_or_else(|| panic!("no {name}"));
            let at = n.bounds().unwrap();
            (egui::pos2(((at.x0 + at.x1) / 2.0) as f32, ((at.y0 + at.y1) / 2.0) as f32), !n.is_disabled())
        };
        let count = bench.app.doc.parts.len();
        // Only now is the board itself a step.
        bench.settle();
        let steps = bench.app.undo_steps();
        let (at, _) = find(&mut bench, "Show the room for plugs");
        click(&mut bench, at);
        bench.settle();
        assert!(bench.app.doc.plug_room(board).is_some() && bench.app.doc.parts.len() == count + 1);
        let (at, _) = find(&mut bench, "Show the room for plugs");
        click(&mut bench, at);
        bench.settle();
        assert_eq!((bench.app.doc.plug_room(board), bench.app.undo_steps()), (None, steps + 2));
        let (at, can) = find(&mut bench, "Cut openings for plugs");
        assert!(can);
        click(&mut bench, at);
        bench.settle();
        assert_eq!((bench.app.undo_steps(), bench.app.doc.parts.len(), bench.app.selection.clone()), (steps + 3, count, vec![board]));
        assert!(!find(&mut bench, "Cut openings for plugs").1, "nothing is left to cut");
        // Another plug needs another opening: the list opens, is used and
        // what is said follows it.
        let list = bench.settle().iter().find(|(_, n)| n.value() == Some("Straight")).expect("no list of plugs").1.bounds().unwrap();
        click(&mut bench, egui::pos2(((list.x0 + list.x1) / 2.0) as f32, ((list.y0 + list.y1) / 2.0) as f32));
        let (at, _) = find(&mut bench, "Right-angled, cable left");
        click(&mut bench, at);
        assert!(find(&mut bench, "Cut openings for plugs").1, "the wall is in the way of a right-angled plug");
        let (at, _) = find(&mut bench, "Show the room for plugs");
        click(&mut bench, at);
        bench.settle();
        assert_eq!(bench.app.doc.plug_turn(board), Some(gp_kernel::plugs::Turn::Left));
    }

    #[test]
    fn linked_copies_change_together_in_one_step() {
        let mut bench = Bench::new("linked");
        bench.boxes(1);
        bench.app.selection = vec![bench.app.doc.parts[0].id];
        bench.settle();
        assert!(crate::command::why_not(&bench.app, "edit-unlink").is_some());
        bench.app.duplicate_linked();
        bench.settle();
        bench.app.copy_count = 2;
        bench.app.copy_offset = [60.0, 0.0, 0.0];
        bench.app.make_copies();
        bench.settle();
        assert_eq!(bench.app.doc.parts.len(), 4, "a copy of a linked part is linked");
        let first = bench.app.doc.parts[0].id;
        assert_eq!(bench.app.doc.linked_with(first).len(), 3);
        // One is changed by hand, and the others with it: one step to undo.
        let steps = bench.app.undo_steps();
        let old = widths(&bench);
        bench.app.doc.part_mut(first).unwrap().shape = gp_kernel::shape::Shape::Box { size: [33.0, 10.0, 10.0] };
        let nodes = bench.settle();
        assert_eq!((widths(&bench), bench.app.undo_steps()), (vec![33.0; 4], steps + 1));
        assert!(crate::terminal::whole(&bench.app).contains("3 linked copies"));
        // The mark in the list of parts selects them all.
        let mark = nodes.iter().find(|n| n.1.label().is_some_and(|l| l.contains(&tr("linked-select")))).expect("a mark at each linked part");
        let b = mark.1.bounds().unwrap();
        click(&mut bench, egui::pos2((b.x0 + b.x1) as f32 / 2.0, (b.y0 + b.y1) as f32 / 2.0));
        assert_eq!(bench.app.selection.len(), 4);
        bench.app.undo();
        assert_eq!(widths(&bench), old);
        // One goes its own way.
        bench.app.selection = vec![first];
        bench.app.let_go_of_copies();
        bench.settle();
        bench.app.doc.part_mut(first).unwrap().shape = gp_kernel::shape::Shape::Box { size: [44.0, 10.0, 10.0] };
        bench.settle();
        assert_eq!(widths(&bench).iter().filter(|w| **w == 44.0).count(), 1);
        assert_eq!(bench.app.doc.linked_with(bench.app.doc.parts[1].id).len(), 2);
    }

    /// One design in several sizes: kept under a name, chosen again, and each
    /// written to a file of its own.
    #[test]
    fn a_design_switches_between_variants_in_the_window() {
        let mut bench = Bench::new("variants");
        bench.app.run_command("set_variable", json!({"name": "wide", "value": "30"})).unwrap();
        bench.boxes(1);
        let id = bench.app.doc.parts[0].id;
        bench.app.run_command("set_formula", json!({"id": id, "field": "width", "formula": "wide"})).unwrap();
        bench.app.variables.open = true;
        let spot = |bench: &mut Bench, name: &str| {
            let nodes = bench.settle();
            let b = nodes.iter().find(|n| n.1.label().is_some_and(|l| l.contains(name))).unwrap_or_else(|| panic!("no {name}")).1.bounds().unwrap();
            egui::pos2((b.x0 + b.x1) as f32 / 2.0, (b.y0 + b.y1) as f32 / 2.0)
        };
        let keep = |bench: &mut Bench, name: &str| {
            let at = spot(bench, &tr("variant-name"));
            click(bench, at);
            bench.press(egui::Modifiers::COMMAND, Key::A);
            bench.frame(vec![Event::Text(name.into())]);
            bench.press(NONE, Key::Enter);
            bench.settle();
        };
        bench.settle();
        let steps = bench.app.undo_steps();
        keep(&mut bench, "tiny");
        assert_eq!((bench.app.doc.variants.len(), bench.app.undo_steps()), (1, steps + 1), "a step that can be undone");
        bench.app.run_command("set_variable", json!({"name": "wide", "value": "70"})).unwrap();
        bench.settle();
        assert!(bench.app.doc.variant_in_use().is_none());
        keep(&mut bench, "huge");
        // Chosen from the list.
        let at = spot(&mut bench, &tr("variant-use"));
        click(&mut bench, at);
        let at = spot(&mut bench, "tiny");
        click(&mut bench, at);
        bench.settle();
        assert_eq!((widths(&bench), bench.app.doc.variant_in_use().map(|v| v.name.as_str())), (vec![30.0], Some("tiny")));
        // Its name stands in the field: another value is kept under it.
        bench.app.run_command("set_variable", json!({"name": "wide", "value": "25"})).unwrap();
        let at = spot(&mut bench, &tr("variant-again"));
        click(&mut bench, at);
        bench.settle();
        assert_eq!((bench.app.doc.variants.len(), bench.app.doc.variant("tiny").unwrap().value("wide")), (2, Some("25")));
        // Files of all of them.
        let folder = std::env::temp_dir().join(format!("mechwright-all-variants-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        crate::variables::write_to(&mut bench.app, folder.clone());
        for _ in 0..400 {
            bench.settle();
            if crate::terminal::whole(&bench.app).contains("2 files written") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(std::fs::read_dir(&folder).map_or(0, Iterator::count), 2, "{}", crate::terminal::whole(&bench.app));
        let _ = std::fs::remove_dir_all(&folder);
        let at = spot(&mut bench, &tr("variant-delete"));
        click(&mut bench, at);
        bench.settle();
        assert_eq!((bench.app.doc.variants.len(), widths(&bench)), (1, vec![25.0]));
        bench.app.undo();
        assert_eq!(bench.app.doc.variants.len(), 2);
    }

    #[test]
    fn a_size_follows_the_name_that_is_typed_into_it() {
        let mut bench = Bench::new("follows");
        bench.app.run_command("set_variable", json!({"name": "wall", "value": "3"})).unwrap();
        bench.boxes(2);
        let ids: Vec<_> = bench.app.doc.parts.iter().map(|p| p.id).collect();
        bench.app.selection = ids.clone();
        let nodes = bench.settle();
        let at = number_named(&nodes, "Width");
        let typed = |bench: &mut Bench, text: &str| {
            click(bench, at);
            bench.press(egui::Modifiers::COMMAND, Key::A);
            bench.frame(vec![Event::Text(text.into())]);
            bench.press(NONE, Key::Enter);
            bench.settle();
        };
        let steps = bench.app.undo_steps();
        typed(&mut bench, "wall*4");
        assert_eq!((widths(&bench), bench.app.undo_steps()), (vec![12.0; 2], steps + 1));
        assert_eq!(bench.app.doc.followers().len(), 2, "both parts follow");
        // Another value for the variable, and both are others.
        bench.app.run_command("set_variable", json!({"name": "wall", "value": "4"})).unwrap();
        bench.settle();
        assert_eq!(widths(&bench), [16.0; 2]);
        // Clicked, the field shows all of its formula to be typed over.
        click(&mut bench, at);
        bench.frame(vec![Event::Text("wall*5".into())]);
        bench.press(NONE, Key::Enter);
        bench.settle();
        assert_eq!(widths(&bench), [20.0; 2]);
        // Left as it was, it goes on as before.
        click(&mut bench, at);
        bench.press(NONE, Key::Enter);
        bench.settle();
        assert_eq!((widths(&bench), bench.app.doc.followers().len()), (vec![20.0; 2], 2));
        // A name nobody knows changes nothing and is said once; a size that
        // makes no sense neither.
        typed(&mut bench, "wal");
        let said = crate::terminal::whole(&bench.app);
        assert_eq!((widths(&bench), said.matches("no variable wal").count()), (vec![20.0; 2], 1), "{said}");
        assert!(said.lines().filter(|l| l.contains("no variable wal")).all(|l| !l.contains('×')), "{said}");
        typed(&mut bench, "wall-9");
        assert_eq!((widths(&bench), bench.app.doc.followers()[0].text.as_str()), (vec![20.0; 2], "wall*5"));
        // Dragging does not end it, a plain number does, also the same one.
        bench.frame(vec![Event::PointerMoved(at)]);
        bench.frame(vec![button(at, true)]);
        bench.frame(vec![Event::PointerMoved(at + Vec2::new(40.0, 0.0))]);
        bench.frame(vec![button(at + Vec2::new(40.0, 0.0), false)]);
        bench.settle();
        assert_eq!((widths(&bench), bench.app.doc.followers().len()), (vec![20.0; 2], 2));
        typed(&mut bench, "20");
        assert_eq!((widths(&bench), bench.app.doc.followers().len()), (vec![20.0; 2], 0));
        // Moved by hand, a place follows no longer.
        bench.app.run_command("set_formula", json!({"id": ids[0], "field": "x", "formula": "wall"})).unwrap();
        bench.settle();
        bench.app.doc.part_mut(ids[0]).unwrap().transform.pos[0] = 9.0;
        bench.settle();
        assert!(bench.app.doc.followers().is_empty());
        bench.app.undo();
        assert_eq!((bench.app.doc.followers().len(), bench.app.doc.part(ids[0]).unwrap().transform.pos[0]), (1, 4.0));
    }

    /// What a form made is opened in it again, and a name typed in a form is
    /// followed.
    #[test]
    fn what_a_form_made_is_changed_in_the_form() {
        let mut bench = Bench::new("remade");
        bench.app.run_command("set_variable", json!({"name": "base", "value": "40"})).unwrap();
        let wait = |bench: &mut Bench| {
            for _ in 0..400 {
                let nodes = bench.settle();
                if bench.app.form.as_ref().is_none_or(|f| f.answer(&bench.app).is_some() || f.failed().is_some() || f.wrong(&bench.app).is_some()) {
                    return nodes;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            panic!("no answer");
        };
        let typed = |bench: &mut Bench, name: &str, text: &str| {
            let nodes = wait(bench);
            click(bench, number_named(&nodes, name));
            bench.press(egui::Modifiers::COMMAND, Key::A);
            bench.frame(vec![Event::Text(text.into())]);
            bench.press(NONE, Key::Enter);
            wait(bench);
        };
        let wide = |bench: &Bench| bench.app.scene.bounds(&bench.app.doc, Some(&[bench.app.doc.parts[0].id])).map(|(lo, hi)| (hi.x - lo.x).round()).unwrap();
        crate::forms::open(&mut bench.app, "add-tray");
        typed(&mut bench, "Width", "base*2");
        crate::forms::apply(&mut bench.app);
        bench.settle();
        assert_eq!((wide(&bench), bench.app.doc.recipes[0].formulas.len()), (80.0, 1));
        bench.app.run_command("set_variable", json!({"name": "base", "value": "50"})).unwrap();
        bench.settle();
        assert_eq!((wide(&bench), crate::remake::followers(&bench.app.doc)), (100.0, vec![(bench.app.doc.parts[0].id, "Width".to_owned(), "base*2".to_owned())]));
        // Back into the form by the button, and another number.
        let id = bench.app.doc.parts[0].id;
        bench.app.selection = vec![id];
        let nodes = bench.settle();
        let b = nodes.iter().find(|n| n.1.label().is_some_and(|l| l.contains(&tr("modify-made")))).expect("the button").1.bounds().unwrap();
        click(&mut bench, egui::pos2((b.x0 + b.x1) as f32 / 2.0, (b.y0 + b.y1) as f32 / 2.0));
        wait(&mut bench);
        assert_eq!(crate::forms::title(&bench.app), "Change: Tray with compartments");
        let steps = bench.app.undo_steps();
        typed(&mut bench, "Width", "70");
        crate::forms::apply(&mut bench.app);
        bench.settle();
        assert_eq!((wide(&bench), bench.app.doc.recipes[0].formulas.len(), bench.app.undo_steps(), bench.app.doc.parts[0].id), (70.0, 0, steps + 1, id));
        bench.app.undo();
        bench.settle();
        assert_eq!((wide(&bench), bench.app.doc.recipes[0].formulas.len()), (100.0, 1));
        // Changed by hand it asks first, and a variable leaves it alone.
        bench.app.run_command("chamfer_edges", json!({"id": id, "distance": 0.5, "edges": [0]})).unwrap();
        bench.settle();
        bench.app.selection = vec![id];
        crate::remake::open(&mut bench.app);
        wait(&mut bench);
        assert!(bench.app.form.as_ref().unwrap().wrong(&bench.app).is_some());
        crate::forms::close(&mut bench.app);
        let before = bench.app.doc.clone();
        bench.app.doc.set_variable("base", "60", &bench.app.fonts).unwrap();
        crate::remake::tell_left(&mut bench.app, &before);
        assert_eq!(wide(&bench), 100.0);
        assert!(crate::terminal::whole(&bench.app).contains("changed by hand"));
        // What was not made by a form has no such button.
        bench.boxes(1);
        bench.app.selection = vec![bench.app.doc.parts.last().unwrap().id];
        assert!(crate::command::why_not(&bench.app, "modify-made").is_some());
    }

    /// A name typed for the teeth of a gear fits the gear it runs with again.
    #[test]
    fn gears_and_scale_and_bend_follow_a_name() {
        let mut bench = Bench::new("follows-gears");
        bench.app.run_command("set_variable", json!({"name": "count", "value": "24"})).unwrap();
        bench.app.run_command("add_gear_pair", json!({"module": 2, "teeth": 20, "mate_teeth": 40, "thickness": 6})).unwrap();
        let ids: Vec<_> = bench.app.doc.parts.iter().map(|p| p.id).collect();
        bench.app.selection = vec![ids[0]];
        let nodes = bench.settle();
        let at = number_named(&nodes, &tr("gear-teeth"));
        click(&mut bench, at);
        bench.press(egui::Modifiers::COMMAND, Key::A);
        bench.frame(vec![Event::Text("count".into())]);
        bench.press(NONE, Key::Enter);
        bench.settle();
        assert_eq!(bench.app.doc.followers().len(), 1);
        let pair = gp_kernel::gear_train::pairs(&bench.app.doc);
        assert!(pair.len() == 1 && gp_kernel::gear_train::fits(&bench.app.doc, &pair[0]));
        assert!((bench.app.doc.links[0].ratio.abs() - 0.6).abs() < 1e-9);
        let names: Vec<String> = gp_kernel::sizes::Field::all().map(crate::variables::called).collect();
        assert!(names.iter().all(|n| !n.is_empty() && !n.contains("form-")), "{names:?}");
        assert!(names.contains(&format!("{} Y", tr("form-bend"))) && names.contains(&tr("form-squeeze")), "{names:?}");
    }

    #[test]
    fn plain_keys_leave_the_parts_alone_behind_a_window() {
        let mut bench = Bench::new("behind");
        bench.boxes(2);
        bench.app.selection = vec![bench.app.doc.parts[0].id];
        bench.settle();
        let (at, chosen) = (first_at(&bench), bench.app.selection.clone());
        // Opened with the mouse, a window has no key focus.
        bench.app.show_shortcuts = true;
        bench.settle();
        for key in [Key::PageDown, Key::ArrowDown, Key::ArrowRight, Key::Delete, Key::B, Key::Enter] {
            bench.press(NONE, key);
        }
        assert_eq!((first_at(&bench), bench.app.selection.clone(), bench.app.doc.parts.len()), (at, chosen, 2));
        assert_eq!(bench.app.tool, Tool::Select);
        bench.app.show_shortcuts = false;
        bench.settle();
        bench.press(NONE, Key::PageDown);
        assert_eq!(bench.app.selection, vec![bench.app.doc.parts[1].id]);
    }

    #[test]
    fn a_box_is_drawn_changed_checked_and_sent_with_the_keys_alone() {
        let mut bench = Bench::new("no-mouse");
        bench.settle();
        bench.press(NONE, Key::B);
        assert_eq!(bench.app.tool, Tool::Box);
        bench.press(NONE, Key::Enter);
        assert!(bench.app.draft != Draft::None, "Enter begins a box in the middle of the view");
        for (text, key) in [("40", Key::Tab), ("30", Key::Tab), ("20", Key::Enter)] {
            bench.frame(vec![Event::Text(text.into())]);
            bench.press(NONE, key);
        }
        bench.settle();
        bench.press(NONE, Key::Enter);
        bench.settle();
        assert_eq!(bench.app.draft, Draft::None, "the box is finished");
        assert_eq!(bench.app.doc.parts.len(), 1);
        let size = match &bench.app.doc.parts[0].shape {
            gp_kernel::shape::Shape::Box { size } => *size,
            _ => panic!("not a box"),
        };
        assert_eq!(size, [40.0, 30.0, 20.0]);
        // Change it: choose it and move it.
        bench.press(NONE, Key::Escape);
        bench.press(NONE, Key::PageDown);
        assert_eq!(bench.app.selection.len(), 1);
        let at = first_at(&bench);
        bench.press(NONE, Key::ArrowRight);
        assert_ne!(first_at(&bench), at);
        // The checks before printing, and the way out to a file.
        bench.press(egui::Modifiers::COMMAND, Key::P);
        bench.settle();
        assert!(crate::print::is_open(&bench.app));
        crate::command::run(&mut bench.app, &bench.ctx.clone(), "file-export");
        bench.settle();
        assert!(bench.app.export_form.is_some());
        assert!(over(&bench), "Export opens with the keys in it");
        bench.press(NONE, Key::Escape);
        bench.settle();
        assert!(bench.app.export_form.is_none());
    }

    #[test]
    fn the_ring_and_the_tool_lists_work_by_key() {
        let mut bench = Bench::new("ring");
        bench.boxes(1);
        select(&mut bench, 1);
        bench.settle();
        bench.press(egui::Modifiers::SHIFT, Key::F10);
        bench.settle();
        assert!(bench.app.pie.is_some());
        assert!(over(&bench), "the ring opens with the keys on its first command");
        let first = focus(&bench);
        bench.press(NONE, Key::Tab);
        bench.frame(Vec::new());
        assert!(over(&bench) && focus(&bench) != first);
        let nodes = bench.settle();
        assert!(bench.focused(&nodes).is_some_and(|name| !name.is_empty()), "a command in the ring says its name");
        bench.press(NONE, Key::Escape);
        bench.settle();
        assert!(bench.app.pie.is_none());
        assert_eq!(focus(&bench), None, "the keys are back in the view");
        assert_eq!(bench.app.selection.len(), 1, "closing the ring keeps the selection");
    }

    #[test]
    fn the_start_screen_is_used_with_the_keys() {
        let mut bench = Bench::new("start-keys");
        bench.settle();
        assert!(crate::start::shows(&bench.app), "an empty project begins with the start screen");
        bench.press(NONE, Key::Tab);
        let nodes = bench.settle();
        assert!(bench.app.mode == Mode::Object, "Tab is not taken for Edit shape there");
        assert!(focus(&bench).is_some(), "Tab goes into the start screen");
        assert_eq!(here(&bench.app, &bench.ctx), Area::View);
        let first = bench.focused(&nodes).unwrap_or_default();
        assert!(!first.is_empty(), "its first card says what it is");
        // Every card is a stop, and F6 goes on to the panels from any of them.
        let mut names = vec![first];
        for _ in 0..4 {
            bench.press(NONE, Key::Tab);
            let nodes = bench.settle();
            assert_eq!(here(&bench.app, &bench.ctx), Area::View, "after {names:?}");
            names.push(bench.focused(&nodes).unwrap_or_default());
        }
        names.dedup();
        assert_eq!(names.len(), 5, "{names:?}");
        bench.press(NONE, Key::F6);
        bench.settle();
        assert_ne!(here(&bench.app, &bench.ctx), Area::View);
        // Space on a card does what the card says and nothing else.
        bench.press(egui::Modifiers::SHIFT, Key::F6);
        bench.settle();
        assert_eq!(here(&bench.app, &bench.ctx), Area::View);
        let four = bench.app.settings.four_views;
        bench.press(NONE, Key::Space);
        bench.settle();
        assert!(!crate::start::shows(&bench.app), "the card was pressed");
        assert_eq!(bench.app.settings.four_views, four);
    }

    #[test]
    fn icons_are_not_read_aloud() {
        assert_eq!(without_icons("\u{e1b0}   Save"), Some("Save".into()));
        assert_eq!(without_icons("\u{e1b0}"), Some(String::new()));
        assert_eq!(without_icons("Save as…"), None);
    }

    #[test]
    fn f6_goes_round_and_comes_back_to_the_view() {
        let mut at = Area::View;
        let mut seen = vec![at];
        for _ in 0..ORDER.len() - 1 {
            at = step(at, false);
            assert!(!seen.contains(&at), "{at:?} twice");
            seen.push(at);
        }
        assert_eq!(step(at, false), Area::View);
        assert_eq!(step(step(Area::Tabs, false), true), Area::Tabs);
    }
}
