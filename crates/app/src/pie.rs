//! The round menu that opens on right-click: a ring of buttons around the
//! pointer, whose contents depend on what is being done at that moment.

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Sense, Stroke, Ui, Vec2};
use egui_phosphor::regular as icon;
use gp_kernel::mesh::BoolOp;
use gp_kernel::scene::JointKind;

use crate::app::{App, Draft, Mode, Tool, tool_info};
use crate::i18n::tr;

const BUTTON: f32 = 40.0;
const SPACING: f32 = 50.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Action {
    Tool(Tool),
    Combine(BoolOp),
    Separate,
    Delete,
    Duplicate,
    /// Copies in a row, by the values typed in Properties.
    Copies,
    DropToPlate,
    ToggleMode,
    ZoomFit,
    SelectAll,
    Joint(JointKind),
    TurnZ,
    Meshwright,
    FinishDraft,
    UndoPoint,
    CancelDraft,
    Edit(crate::edit::Op),
}

pub struct Item {
    pub icon: &'static str,
    pub label: String,
    pub action: Action,
    pub enabled: bool,
    /// The tool in hand, or the setting that is on: drawn lit.
    pub active: bool,
}

pub struct Pie {
    pub center: Pos2,
    pub items: Vec<Item>,
    /// What the actions apply to, shown in the middle on hover.
    pub scope: String,
    opened_at: f64,
    /// The window it was opened in: a view may have one of its own.
    home: egui::ViewportId,
}

fn item(icon: &'static str, key: &str, action: Action) -> Item {
    Item { icon, label: tr(key), action, enabled: true, active: false }
}

/// The buttons for the current situation.
fn items_for(app: &App) -> (Vec<Item>, String) {
    let tool = |t: Tool| {
        let info = tool_info(t);
        Item { active: app.tool == t, ..item(info.icon, info.key, Action::Tool(t)) }
    };
    // Mid-drawing: only what finishes or abandons the shape.
    match &app.draft {
        Draft::Points { .. } => {
            return (
                vec![
                    item(icon::CHECK, "pie-finish", Action::FinishDraft),
                    item(icon::ARROW_U_UP_LEFT, "pie-undo-point", Action::UndoPoint),
                    item(icon::X, "pie-cancel", Action::CancelDraft),
                ],
                tr(tool_info(app.tool).key),
            );
        }
        Draft::Pull { .. } | Draft::Footprint { .. } => {
            return (
                vec![item(icon::CHECK, "pie-finish", Action::FinishDraft), item(icon::X, "pie-cancel", Action::CancelDraft)],
                tr(tool_info(app.tool).key),
            );
        }
        Draft::None => {}
    }
    if app.mode == Mode::Edit {
        let mut list = crate::edit::pie_items(app);
        list.push(item(icon::CUBE, "mode-object", Action::ToggleMode));
        list.push(item(icon::CORNERS_OUT, "view-fit", Action::ZoomFit));
        return (list, tr("mode-edit"));
    }
    let n = app.selection.len();
    if n == 0 {
        // Every tool of the toolbar, in its order, with the one in hand lit.
        let mut list: Vec<Item> = crate::app::TOOLS.iter().map(|info| tool(info.tool)).collect();
        list.push(item(icon::SELECTION_ALL, "edit-select-all", Action::SelectAll));
        list.push(item(icon::CORNERS_OUT, "view-fit", Action::ZoomFit));
        return (list, tr("pie-nothing-selected"));
    }
    let mut list = vec![tool(Tool::Select), tool(Tool::Lasso), item(icon::PENCIL_SIMPLE, "mode-edit", Action::ToggleMode)];
    if n >= 2 {
        list.push(item(icon::UNITE, "bool-union", Action::Combine(BoolOp::Add)));
        list.push(item(icon::SUBTRACT, "bool-subtract", Action::Combine(BoolOp::Subtract)));
        list.push(item(icon::INTERSECT, "bool-intersect", Action::Combine(BoolOp::Intersect)));
    }
    list.push(item(icon::EXCLUDE, "bool-separate", Action::Separate));
    list.push(item(icon::COPY, "edit-duplicate", Action::Duplicate));
    list.push(item(icon::DOTS_THREE_OUTLINE, "props-copies-make", Action::Copies));
    list.push(item(icon::ARROW_CLOCKWISE, "pie-turn", Action::TurnZ));
    list.push(item(icon::DOWNLOAD_SIMPLE, "tool-drop", Action::DropToPlate));
    if n == 1 {
        list.push(item(icon::ARROWS_CLOCKWISE, "joint-add-hinge", Action::Joint(JointKind::Hinge)));
        list.push(item(icon::ARROWS_HORIZONTAL, "joint-add-slider", Action::Joint(JointKind::Slider)));
    }
    list.push(item(icon::PAPER_PLANE_TILT, "file-send-meshwright", Action::Meshwright));
    list.push(item(icon::CORNERS_OUT, "view-fit", Action::ZoomFit));
    list.push(item(icon::TRASH, "edit-delete", Action::Delete));
    let scope = if n == 1 {
        app.doc.part(app.selection[0]).map(|p| p.name.clone()).unwrap_or_default()
    } else {
        crate::i18n::trf("pie-parts-selected", &[&n])
    };
    (list, scope)
}

pub fn open(app: &mut App, at: Pos2, time: f64, home: egui::ViewportId) {
    let (items, scope) = items_for(app);
    app.pie = Some(Pie { center: at, items, scope, opened_at: time, home });
}

fn run(app: &mut App, action: Action, ctx: &egui::Context) {
    match action {
        Action::Tool(t) => app.set_tool(t),
        Action::Combine(op) => app.combine(op),
        Action::Separate => app.separate(),
        Action::Delete => app.delete_selection(),
        Action::Duplicate => app.duplicate_selection(),
        Action::Copies => app.make_copies(),
        Action::DropToPlate => app.drop_to_plate(),
        Action::ToggleMode => app.toggle_mode(),
        Action::ZoomFit => app.zoom_fit(),
        Action::SelectAll => app.select_all(),
        Action::Joint(kind) => app.add_joint(kind),
        Action::TurnZ => app.rotate_selection(2, 90.0),
        Action::Meshwright => app.send_to_meshwright(),
        Action::FinishDraft => match app.draft {
            Draft::Points { .. } => {
                let index = app.active_view;
                let cam = app.views[index];
                let at = ctx.pointer_hover_pos().unwrap_or_default();
                crate::viewport::finish_points(app, at, &cam, app.view_rects[index]);
            }
            Draft::Pull { .. } => app.commit_draft(),
            _ => {}
        },
        Action::UndoPoint => {
            if let Draft::Points { pts, .. } = &mut app.draft {
                pts.pop();
            }
        }
        Action::CancelDraft => app.draft = Draft::None,
        Action::Edit(op) => crate::edit::apply(app, op),
    }
}

/// Draw the open menu and act on a click. Call once per frame, on top.
pub fn show(app: &mut App, ui: &mut Ui) {
    let Some(pie) = &app.pie else { return };
    let ctx = ui.ctx().clone();
    if pie.home != ctx.viewport_id() {
        return;
    }
    let skin = app.skin.clone();
    let now = ctx.input(|i| i.time);
    // Grows from half size over a fifth of a second.
    let t = (((now - pie.opened_at) / 0.2) as f32).clamp(0.0, 1.0);
    let grow = 0.5 + 0.5 * (1.0 - (1.0 - t).powi(3));
    if t < 1.0 {
        ctx.request_repaint();
    }
    let n = pie.items.len().max(1);
    let radius = (n as f32 * SPACING / std::f32::consts::TAU).ceil().max(72.0);
    // Keep the whole ring on screen.
    let screen = ctx.content_rect().shrink(radius + 34.0);
    let center = if screen.is_positive() { screen.clamp(pie.center) } else { ctx.content_rect().center() };

    let mut chosen: Option<Action> = None;
    let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let mut over_any = false;
    let mut hovered_label: Option<(Pos2, String)> = None;

    egui::Area::new(egui::Id::unique("pie-menu")).order(egui::Order::Foreground).fixed_pos(Pos2::ZERO).interactable(true).show(&ctx, |ui| {
        let painter = ui.painter().clone();
        painter.circle_stroke(center, radius * grow, Stroke::new(1.0, crate::skin::faded(skin.border, 0.6)));
        for (i, it) in pie.items.iter().enumerate() {
            let angle = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * i as f32 / n as f32;
            let pos = center + Vec2::angled(angle) * radius * grow;
            let rect = egui::Rect::from_center_size(pos, Vec2::splat(BUTTON));
            let response = ui.interact(rect, egui::Id::unique(("pie-item", i)), if it.enabled { Sense::click() } else { Sense::hover() });
            let hot = response.hovered() && it.enabled;
            over_any |= response.hovered();
            let size = if hot { BUTTON * 1.1 } else { BUTTON } * grow / 2.0;
            let (fill, ink) = if hot {
                (skin.accent, skin.on_accent)
            } else if it.active {
                (crate::skin::faded(skin.accent, 0.28), skin.accent_2)
            } else if it.enabled {
                (skin.elevated, skin.text)
            } else {
                (skin.panel, crate::skin::faded(skin.muted, 0.5))
            };
            painter.circle_filled(pos + Vec2::new(0.0, 2.0), size + 1.0, Color32::from_black_alpha(70));
            painter.circle(pos, size, fill, Stroke::new(if it.active { 2.0 } else { 1.0 }, if hot || it.active { skin.accent_2 } else { skin.border }));
            painter.text(pos, Align2::CENTER_CENTER, it.icon, FontId::proportional(18.0), ink);
            if response.hovered() {
                hovered_label = Some((pos + Vec2::new(0.0, BUTTON / 2.0 + 6.0), it.label.clone()));
            }
            if response.clicked() {
                chosen = Some(it.action);
            }
        }
        // The middle closes the menu and says what it applies to.
        let middle = egui::Rect::from_center_size(center, Vec2::splat(BUTTON));
        let response = ui.interact(middle, egui::Id::unique("pie-centre"), Sense::click());
        over_any |= response.hovered();
        painter.circle(center, BUTTON / 2.0 * grow, if response.hovered() { skin.hover } else { skin.panel }, Stroke::new(1.0, skin.border));
        painter.circle_filled(center, 4.0, skin.muted);
        if response.clicked() {
            close = true;
        }
        if response.hovered() && !pie.scope.is_empty() {
            hovered_label = Some((center + Vec2::new(0.0, BUTTON / 2.0 + 6.0), pie.scope.clone()));
        }
        if let Some((at, text)) = hovered_label {
            let galley = painter.layout_no_wrap(text, FontId::proportional(12.0), skin.text);
            let bg = egui::Rect::from_min_size(at - Vec2::new(galley.size().x / 2.0, 0.0), galley.size()).expand2(Vec2::new(6.0, 3.0));
            painter.rect_filled(bg, 4.0, Color32::from_black_alpha(215));
            painter.galley(bg.min + Vec2::new(6.0, 3.0), galley, skin.text);
        }
    });

    // A press anywhere else closes it; so does losing the window.
    let pressed_outside = ctx.input(|i| i.pointer.any_pressed()) && !over_any && t > 0.3;
    if pressed_outside || !ctx.input(|i| i.focused) {
        close = true;
    }
    if let Some(action) = chosen {
        app.pie = None;
        run(app, action, &ctx);
    } else if close {
        app.pie = None;
    }
}
