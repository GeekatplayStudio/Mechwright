//! Command search (Ctrl+K) and the form that runs any command of the API
//! from the window: every field of the command's description becomes an
//! input, so mechanisms, checks and exports all get a dialog.

use std::collections::HashMap;
use std::sync::OnceLock;

use eframe::egui::{self, Align, Key, KeyboardShortcut, Layout, Modifiers, RichText, Ui};
use egui_phosphor::regular as icon;
use serde_json::{Map, Value, json};

use gp_kernel::export::FORMATS;
use gp_kernel::mesh::BoolOp;
use gp_kernel::scene::JointKind;

use gp_kernel::shape::Shape;

use crate::app::{App, Flag, Pending, TOOLS, ToastKind, ViewLayout};
use crate::camera::ViewKind;
use crate::dock::{MODULES, Place};
use crate::exporting::{Files, open_with};
use crate::i18n::{LANGUAGES, tr, tr_in, trf};

/// Commands of the API that only make sense for a program driving the app.
#[cfg(test)]
pub const HIDDEN: [&str; 16] = [
    "new_project", "open_project", "save_project", "undo", "redo", "checkpoint", "restore_checkpoint", "batch", "run_script", "save_script", "show_in_window", "work_in_window", "selection_in_window", "send_to_meshwright", "snapshot", "list_fonts",
];

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Number,
    Integer,
    Text,
    Flag,
    Vec3,
    Ids,
    Json,
    File,
    Folder,
    /// One of a fixed set of values, listed in the input's `options`.
    Choice,
}

struct Input {
    name: String,
    about: String,
    kind: Kind,
    required: bool,
    text: String,
    /// For yes/no inputs: 0 leaves it out, 1 yes, 2 no.
    choice: u8,
    /// For an input with a fixed set of values: the values.
    options: Vec<String>,
}

pub struct Form {
    tool: &'static str,
    about: &'static str,
    reads: bool,
    inputs: Vec<Input>,
    result: String,
}

#[derive(Default)]
pub struct State {
    pub open: bool,
    query: String,
    cursor: usize,
    focus: bool,
    pub form: Option<Form>,
}

const CMD: Modifiers = Modifiers::COMMAND;
const CMD_SHIFT: Modifiers = Modifiers { shift: true, ..Modifiers::COMMAND };
const NONE: Modifiers = Modifiers::NONE;

/// How many commands the search remembers.
const RECENT: usize = 8;

pub type Shortcut = Option<(Modifiers, Key)>;
pub type Run = Box<dyn Fn(&mut App, &egui::Context)>;

/// A command of the window itself, by the locale key of its name. Where it
/// is found is in `menus.rs`.
struct Action {
    icon: &'static str,
    key: &'static str,
    shortcut: Shortcut,
    /// For a setting that is on or off: whether it is on.
    on: Option<fn(&App) -> bool>,
    run: fn(&mut App, &egui::Context),
}

const fn act(icon: &'static str, key: &'static str, shortcut: Shortcut, run: fn(&mut App, &egui::Context)) -> Action {
    Action { icon, key, shortcut, on: None, run }
}

const fn toggle_of(key: &'static str, on: fn(&App) -> bool, run: fn(&mut App, &egui::Context)) -> Action {
    Action { icon: icon::CHECK, key, shortcut: None, on: Some(on), run }
}

/// The commands that are always there. Those that depend on what is found
/// on this computer or chosen in the settings are made in `entries`.
const ACTIONS: &[Action] = &[
    act(icon::FILE_PLUS, "file-new", Some((CMD, Key::N)), |a, c| a.guarded(Pending::New, c)),
    act(icon::FOLDER_OPEN, "file-open", Some((CMD, Key::O)), |a, c| a.guarded(Pending::Open, c)),
    act(icon::BROOM, "file-recent-clear", None, |a, _| a.settings.recent.clear()),
    act(icon::FILE_ARROW_DOWN, "file-import-mesh", None, |a, _| a.import_mesh()),
    act(icon::X, "file-close-tab", Some((CMD, Key::W)), |a, c| a.guarded(Pending::CloseTab(a.active_tab), c)),
    act(icon::FLOPPY_DISK, "file-save", Some((CMD, Key::S)), |a, _| {
        a.save(false);
    }),
    act(icon::FLOPPY_DISK_BACK, "file-save-as", Some((CMD_SHIFT, Key::S)), |a, _| {
        a.save(true);
    }),
    toggle_of("file-autosave", |a| a.settings.autosave, |a, _| a.settings.autosave ^= true),
    toggle_of("file-keep-steps", |a| a.settings.keep_steps, |a, _| a.set_keep_steps(!a.settings.keep_steps)),
    act(icon::LIST_CHECKS, "file-print", Some((CMD, Key::P)), |a, _| crate::print::open(a)),
    act(icon::EXPORT, "file-export", None, |a, _| crate::exporting::open(a)),
    act(icon::REPEAT, "file-export-again", Some((CMD, Key::E)), |a, _| crate::exporting::again(a)),
    act(icon::GIF, "file-record-turntable", None, |a, _| a.record_turntable("gif")),
    act(icon::VIDEO_CAMERA, "file-record-video", None, |a, _| a.record_turntable("mp4")),
    act(icon::BLUEPRINT, "file-drawing", None, |a, _| a.drawing_sheet()),
    act(icon::PAPER_PLANE_TILT, "file-send-meshwright", Some((CMD_SHIFT, Key::E)), |a, _| a.send_to_meshwright()),
    act(icon::SHARE_NETWORK, "file-send-blender", None, |a, _| a.send_to_blender()),
    act(icon::SCROLL, "file-run-script", None, |a, _| a.run_script()),
    act(icon::SIGN_OUT, "file-quit", Some((CMD, Key::Q)), |a, c| a.guarded(Pending::Quit, c)),
    act(icon::SLIDERS_HORIZONTAL, "settings-title", Some((CMD, Key::Comma)), |a, _| crate::settings::open(a)),
    toggle_of("settings-names", |a| a.settings.tool_names, |a, _| a.settings.tool_names ^= true),
    act(icon::ARROW_COUNTER_CLOCKWISE, "edit-undo", Some((CMD, Key::Z)), |a, _| a.undo()),
    act(icon::ARROW_CLOCKWISE, "edit-redo", Some((CMD, Key::Y)), |a, _| a.redo()),
    act(icon::CLOCK_COUNTER_CLOCKWISE, "edit-steps", None, |a, _| a.show_steps = !a.show_steps),
    act(icon::FUNCTION, "edit-variables", None, |a, _| a.variables.open ^= true),
    act(icon::COPY, "edit-copy", Some((CMD, Key::C)), |a, _| a.copy_selection()),
    act(icon::SCISSORS, "edit-cut", Some((CMD, Key::X)), |a, _| a.cut_selection()),
    act(icon::CLIPBOARD, "edit-paste", Some((CMD, Key::V)), |a, _| a.paste()),
    act(icon::EYE_SLASH, "edit-hide", Some((NONE, Key::H)), |a, _| a.hide_selection()),
    act(icon::EYE, "edit-show-all", Some((Modifiers::SHIFT, Key::H)), |a, _| a.show_all()),
    act(icon::CUBE_FOCUS, "edit-isolate", Some((Modifiers::ALT, Key::H)), |a, _| a.isolate_selection()),
    act(icon::LOCK_KEY, "edit-lock", Some((CMD, Key::L)), |a, _| a.lock_selection()),
    act(icon::LOCK_KEY_OPEN, "edit-unlock-all", Some((CMD_SHIFT, Key::L)), |a, _| a.set_flag(Flag::Locked, None, false)),
    act(icon::CUBE_TRANSPARENT, "edit-see-through", None, |a, _| a.see_through_selection()),
    act(icon::EYE_CLOSED, "parts-all-hide", None, |a, _| a.set_flag(Flag::Hidden, None, true)),
    act(icon::LOCK_SIMPLE, "parts-all-lock", None, |a, _| a.set_flag(Flag::Locked, None, true)),
    act(icon::GHOST, "parts-all-see-through", None, |a, _| a.set_flag(Flag::SeeThrough, None, true)),
    act(icon::SQUARE, "parts-all-solid", None, |a, _| a.set_flag(Flag::SeeThrough, None, false)),
    act(icon::COPY_SIMPLE, "edit-duplicate", Some((CMD, Key::D)), |a, _| a.duplicate_selection()),
    act(icon::EQUALS, "edit-duplicate-linked", Some((CMD_SHIFT, Key::D)), |a, _| a.duplicate_linked()),
    act(icon::NOT_EQUALS, "edit-unlink", None, |a, _| a.let_go_of_copies()),
    act(icon::TRASH, "edit-delete", Some((NONE, Key::Delete)), |a, _| a.delete_selection()),
    act(icon::TEXTBOX, "edit-rename", Some((NONE, Key::F2)), |a, _| crate::panels::start_rename(a)),
    act(icon::NOTE_PENCIL, "modify-made", None, |a, _| crate::remake::open(a)),
    act(icon::BEZIER_CURVE, "modify-outline", None, |a, _| crate::outline::open(a)),
    act(icon::RECORD, "path-round", None, |a, _| crate::path_edit::give(a, "path-round")),
    act(icon::STOP, "path-square", None, |a, _| crate::path_edit::give(a, "path-square")),
    act(icon::OCTAGON, "path-polygon", None, |a, _| crate::path_edit::give(a, "path-polygon")),
    act(icon::STAR, "path-star", None, |a, _| crate::path_edit::give(a, "path-star")),
    act(icon::ROAD_HORIZON, "path-wall", None, |a, _| crate::path_edit::give(a, "path-wall")),
    act(icon::PAINT_BUCKET, "path-filled", None, |a, _| crate::path_edit::give(a, "path-filled")),
    act(icon::SELECTION_BACKGROUND, "path-outline-of", None, |a, _| crate::path_edit::give(a, "path-outline-of")),
    act(icon::SCRIBBLE_LOOP, "path-line", None, |a, _| crate::path_edit::give(a, "path-line")),
    act(icon::CIRCLE_HALF_TILT, "path-slice", None, |a, _| crate::path_edit::add_slice(a)),
    act(icon::VECTOR_TWO, "path-bend", None, |a, _| crate::path_edit::bend(a)),
    toggle_of("path-closed", |a| crate::path_edit::is_closed(a), |a, _| crate::path_edit::close(a)),
    act(icon::VECTOR_THREE, "path-along", None, |a, _| crate::path_edit::along(a)),
    act(icon::TRIANGLE_DASHED, "path-free", None, |a, _| crate::path_edit::free(a)),
    act(icon::FOLDER_SIMPLE_PLUS, "modify-group", Some((CMD, Key::G)), |a, _| crate::panels::group_selection(a)),
    act(icon::FOLDER_SIMPLE_MINUS, "modify-ungroup", Some((CMD_SHIFT, Key::G)), |a, _| crate::panels::ungroup_selection(a)),
    act(icon::SELECTION_ALL, "edit-select-all", Some((CMD, Key::A)), |a, _| a.select_all()),
    // Without a mouse: the next part, and a step of the grid at a time.
    act(icon::CARET_CIRCLE_DOWN, "edit-select-next", Some((NONE, Key::PageDown)), |a, _| crate::access::select_next(a, false)),
    act(icon::CARET_CIRCLE_UP, "edit-select-previous", Some((NONE, Key::PageUp)), |a, _| crate::access::select_next(a, true)),
    act(icon::ARROW_LEFT, "edit-nudge-left", Some((NONE, Key::ArrowLeft)), |a, c| crate::access::nudge(a, c, -1.0, 0.0)),
    act(icon::ARROW_RIGHT, "edit-nudge-right", Some((NONE, Key::ArrowRight)), |a, c| crate::access::nudge(a, c, 1.0, 0.0)),
    act(icon::ARROW_UP, "edit-nudge-up", Some((NONE, Key::ArrowUp)), |a, c| crate::access::nudge(a, c, 0.0, 1.0)),
    act(icon::ARROW_DOWN, "edit-nudge-down", Some((NONE, Key::ArrowDown)), |a, c| crate::access::nudge(a, c, 0.0, -1.0)),
    act(icon::CORNERS_OUT, "view-fit", Some((NONE, Key::F)), |a, _| a.zoom_fit()),
    act(icon::SQUARES_FOUR, "view-four", Some((NONE, Key::Space)), |a, _| a.settings.four_views ^= true),
    toggle_of("view-apart", |a| crate::apart::on(a), |a, _| crate::apart::toggle(a)),
    toggle_of("view-open", |a| crate::apart::is_open(a), |a, _| crate::apart::open_or_shut(a)),
    act(icon::BOUNDING_BOX, "look-corner", Some((NONE, Key::Num0)), |a, _| a.look_from(0)),
    act(icon::NUMBER_ONE, "look-front", Some((NONE, Key::Num1)), |a, _| a.look_from(1)),
    act(icon::NUMBER_TWO, "look-back", Some((NONE, Key::Num2)), |a, _| a.look_from(2)),
    act(icon::NUMBER_THREE, "look-right", Some((NONE, Key::Num3)), |a, _| a.look_from(3)),
    act(icon::NUMBER_FOUR, "look-left", Some((NONE, Key::Num4)), |a, _| a.look_from(4)),
    act(icon::NUMBER_FIVE, "look-top", Some((NONE, Key::Num5)), |a, _| a.look_from(5)),
    act(icon::NUMBER_SIX, "look-bottom", Some((NONE, Key::Num6)), |a, _| a.look_from(6)),
    toggle_of("view-grid", |a| a.settings.show_grid, |a, _| a.settings.show_grid ^= true),
    toggle_of("view-edges", |a| a.settings.show_edges, |a, _| a.settings.show_edges ^= true),
    toggle_of("view-numbers", |a| a.settings.show_numbers, |a, _| a.settings.show_numbers ^= true),
    toggle_of("view-snap", |a| a.settings.snap, |a, _| a.settings.snap ^= true),
    toggle_of("view-handles", |a| a.settings.show_handles, |a, _| a.settings.show_handles ^= true),
    act(icon::ARROW_FAT_LINES_RIGHT, "view-area-next", Some((NONE, Key::F6)), |a, c| crate::access::go(a, c, false)),
    act(icon::ARROW_FAT_LINES_LEFT, "view-area-previous", Some((Modifiers::SHIFT, Key::F6)), |a, c| crate::access::go(a, c, true)),
    act(icon::CIRCLE_DASHED, "view-ring", Some((Modifiers::SHIFT, Key::F10)), |a, c| crate::pie::open_by_key(a, c)),
    act(icon::PLUS, "workspace-add", None, |a, _| a.add_workspace()),
    act(icon::MINUS, "workspace-remove", None, |a, _| a.remove_workspace(a.settings.workspace)),
    act(icon::ARROW_U_UP_LEFT, "dock-reset", None, |a, _| crate::dock::usual_arrangement(a)),
    toggle_of("window-side-panel", |a| a.settings.show_right_panel, |a, _| a.settings.show_right_panel ^= true),
    Action { shortcut: Some((CMD, Key::Backtick)), ..toggle_of("terminal-open", |a| crate::terminal::is_open(a), |a, _| crate::terminal::toggle(a)) },
    act(icon::NOTEPAD, "terminal-copy", None, |a, c| crate::terminal::copy_all(a, c)),
    act(icon::FILE_TXT, "terminal-save", None, |a, _| crate::terminal::save(a)),
    act(icon::BACKSPACE, "terminal-clear", None, |a, _| a.terminal.clear()),
    toggle_of("window-guests", |a| a.settings.guests, |a, _| a.settings.guests ^= true),
    toggle_of("window-accept-files", |a| a.settings.accept_files, |a, _| a.settings.accept_files ^= true),
    act(icon::BOOKS, "library-open", Some((NONE, Key::G)), |a, _| crate::library::toggle(a)),
    act(icon::SEAL_CHECK, "library-proven", None, |a, _| crate::library::open(a, crate::library::PROVEN)),
    act(icon::PENCIL_SIMPLE, "mode-edit", Some((NONE, Key::E)), |a, _| a.toggle_mode()),
    act(icon::UNITE, "bool-union", Some((CMD, Key::U)), |a, _| a.combine(BoolOp::Add)),
    act(icon::SUBTRACT, "bool-subtract", Some((CMD_SHIFT, Key::X)), |a, _| a.combine(BoolOp::Subtract)),
    act(icon::INTERSECT, "bool-intersect", Some((CMD, Key::I)), |a, _| a.combine(BoolOp::Intersect)),
    act(icon::EXCLUDE, "bool-separate", Some((CMD_SHIFT, Key::U)), |a, _| a.separate()),
    act(icon::FLIP_HORIZONTAL, "mirror-x", None, |a, _| a.mirror(0)),
    act(icon::ARROWS_IN_LINE_HORIZONTAL, "mirror-y", None, |a, _| a.mirror(1)),
    act(icon::FLIP_VERTICAL, "mirror-z", None, |a, _| a.mirror(2)),
    act(icon::ARROW_ARC_LEFT, "turn-x", None, |a, _| a.rotate_selection(0, 90.0)),
    act(icon::ARROW_BEND_UP_RIGHT, "turn-y", None, |a, _| a.rotate_selection(1, 90.0)),
    act(icon::ARROW_ARC_RIGHT, "turn-z", None, |a, _| a.rotate_selection(2, 90.0)),
    act(icon::ARROW_LINE_DOWN, "tool-drop", None, |a, _| a.drop_to_plate()),
    act(icon::DOTS_THREE_OUTLINE, "props-copies-make", None, |a, _| a.make_copies()),
    act(icon::ARROWS_CLOCKWISE, "joint-add-hinge", None, |a, _| a.add_joint(JointKind::Hinge)),
    act(icon::ARROWS_HORIZONTAL, "joint-add-slider", None, |a, _| a.add_joint(JointKind::Slider)),
    act(icon::HANDSHAKE, "modify-match-gears", None, |a, _| crate::gear_match::open(a)),
    toggle_of("clash-check", |a| a.check_clashes, |a, _| a.check_clashes ^= true),
    act(icon::SCALES, "print-strength", Some((CMD, Key::Num4)), |a, _| crate::flow::go(a, crate::flow::Step::Strength)),
    act(icon::PENCIL_RULER, "step-build", Some((CMD, Key::Num1)), |a, _| crate::flow::go(a, crate::flow::Step::Build)),
    act(icon::PULSE, "step-test", Some((CMD, Key::Num2)), |a, _| crate::flow::go(a, crate::flow::Step::Test)),
    act(icon::PALETTE, "step-materials", Some((CMD, Key::Num3)), |a, _| crate::flow::go(a, crate::flow::Step::Materials)),
    act(icon::DOTS_NINE, "print-arrange", None, |a, _| crate::print::arrange(a)),
    act(icon::ARROWS_MERGE, "modify-together", None, |a, _| a.put_together()),
    act(icon::LIST_NUMBERS, "print-sheet", None, |a, _| a.assembly_sheet()),
    act(icon::ARROWS_SPLIT, "tool-split", None, |a, _| a.split_parts()),
    act(icon::ERASER, "tool-clear-marks", None, |a, _| a.marks.clear()),
    act(icon::DOWNLOAD_SIMPLE, "plugins-install", None, |a, _| a.install_plugin()),
    act(icon::FOLDER, "plugins-open-folder", None, |a, _| a.open_plugins_folder()),
    act(icon::RECYCLE, "plugins-reload", None, |a, _| a.reload_plugins()),
    act(icon::MAGNIFYING_GLASS, "help-commands", Some((CMD, Key::K)), |a, _| toggle(a)),
    act(icon::BOOK_OPEN, "help-manual", None, |a, _| crate::manual::open(a, "")),
    act(icon::GRADUATION_CAP, "help-lessons", None, |a, _| crate::tutor::open_list(a)),
    act(icon::HOUSE, "help-start", None, |a, _| crate::start::call(a)),
    toggle_of("settings-start", |a| a.settings.start_screen, |a, _| a.settings.start_screen ^= true),
    act(icon::KEYBOARD, "help-shortcuts", Some((NONE, Key::F1)), |a, _| a.show_shortcuts = true),
    act(icon::ARROW_CIRCLE_DOWN, "help-check-updates", None, |a, _| crate::update::check(a, true)),
    toggle_of("settings-updates", |a| a.settings.check_updates, |a, _| a.settings.check_updates ^= true),
    act(icon::CERTIFICATE, "help-licence", None, |a, _| crate::licence::open(a)),
    act(icon::INFO, "help-about", None, |a, _| a.show_about = true),
];

/// Commands that open the form of an API command: name, command and icon.
const FORMS: &[(&str, &str, &str)] = &[
    ("file-publish", "export_package", icon::PACKAGE),
    ("add-hull", "add_hull", icon::DIAMOND),
    ("add-rock", "add_rock", icon::MOUNTAINS),
    ("modify-circle", "circular_copy", icon::CIRCLES_THREE),
    ("modify-snap", "snap_parts", icon::STACK_SIMPLE),
    ("modify-follow", "add_following_plate", icon::CARDS),
    ("modify-cut-plane", "cut_plane", icon::KNIFE),
    ("modify-split", "split_model", icon::SQUARE_SPLIT_HORIZONTAL),
    ("modify-cut-clearance", "cut_with_clearance", icon::STAMP),
    ("modify-cut-seat", "cut_seat", icon::SQUARE_HALF_BOTTOM),
    ("modify-optimize-train", "optimize_gear_train", icon::SHUFFLE),
    ("modify-mount-gears", "mount_gears", icon::TREE_STRUCTURE),
    ("modify-gear-load", "gear_train_info", icon::BARBELL),
    ("joint-ball", "add_ball_joint", icon::BASEBALL),
    ("joint-link", "link_joints", icon::LINK),
    ("joint-curve", "set_cam_curve", icon::CHART_LINE),
    ("joint-unlink", "unlink_joint", icon::LINK_BREAK),
    ("joint-attach", "set_parent", icon::PAPERCLIP),
    ("joint-spring", "attach_spring", icon::ARROW_FAT_LINE_RIGHT),
    ("print-run", "run_mechanism", icon::TIMER),
    ("print-compare", "compare_test_print", icon::CLIPBOARD_TEXT),
    ("print-parts", "parts_list", icon::LIST_BULLETS),
    ("print-material", "recommend_material", icon::FLASK),
    ("print-fits", "fit_clearance", icon::GAUGE),
    ("print-stack", "tolerance_stack", icon::PLUS_MINUS),
    ("print-heat", "check_heat", icon::THERMOMETER_HOT),
    ("print-gap-between", "measure_gap", icon::ARROWS_OUT_LINE_HORIZONTAL),
];

/// Commands of the API that the window does in its own way: the command and
/// the home of what does it here. Their raw forms are marked Advanced.
const COVERED: &[(&str, &str)] = &[
    ("list_examples", "library-proven"),
    ("list_parts", "window-side-panel"),
    ("get_part", "window-side-panel"),
    ("update_part", "window-side-panel"),
    ("form_part", "window-side-panel"),
    ("set_material", "step-materials"),
    ("paint_surface", "step-materials"),
    ("clear_surfaces", "step-materials"),
    ("list_materials", "print-material"),
    ("fit_report", "file-print"),
    ("apply_fits", "file-print"),
    ("estimate_strength", "print-strength"),
    ("stress_analysis", "print-strength"),
    ("export_parts_list", "print-parts"),
    ("spring_info", "add-spring"),
    ("cut_fastener_holes", "window-side-panel"),
    ("add_box", "tool-box"),
    ("add_cylinder", "tool-cylinder"),
    ("add_sphere", "tool-sphere"),
    ("add_pyramid", "tool-pyramid"),
    ("add_extrusion", "tool-polygon"),
    ("add_sketch", "modify-outline"),
    ("add_path", "tool-pen"),
    ("change_path", "tool-pen"),
    ("path_info", "tool-pen"),
    ("shape_path", "path-round"),
    ("add_path_slice", "path-slice"),
    ("change_path_slice", "path-slice"),
    ("path_from_outline", "path-along"),
    ("list_pieces", "bool-separate"),
    ("change_piece", "bool-separate"),
    ("copy_piece", "bool-separate"),
    ("take_out_piece", "bool-separate"),
    ("list_variables", "edit-variables"),
    ("set_variable", "edit-variables"),
    ("delete_variable", "edit-variables"),
    ("save_variant", "edit-variables"),
    ("use_variant", "edit-variables"),
    ("delete_variant", "edit-variables"),
    ("export_variants", "edit-variables"),
    ("set_formula", "window-side-panel"),
    ("change_sketch", "modify-outline"),
    ("sketch_info", "modify-outline"),
    ("follow_outline", "modify-outline"),
    ("add_text", "tool-text"),
    ("add_fastener", "add-bolt"),
    ("fastener_info", "add-bolt"),
    ("add_gear", "add-gear"),
    ("add_gear_pair", "add-gear"),
    ("gear_info", "add-gear"),
    ("match_gears", "modify-match-gears"),
    ("delete_parts", "edit-delete"),
    ("duplicate_parts", "edit-duplicate"),
    ("unlink_parts", "edit-unlink"),
    ("change_made", "modify-made"),
    ("list_elements", "mode-edit"),
    ("chamfer_edges", "mode-edit"),
    ("fillet_edges", "mode-edit"),
    ("push_pull_face", "mode-edit"),
    ("move_elements", "mode-edit"),
    ("split_edge", "mode-edit"),
    ("cut_around", "mode-edit"),
    ("draw_inner_outline", "mode-edit"),
    ("remove_elements", "mode-edit"),
    ("merge_points", "mode-edit"),
    ("bridge_faces", "mode-edit"),
    ("smooth_part", "mode-edit"),
    ("combine", "bool-union"),
    ("separate", "bool-separate"),
    ("add_joint", "joint-add-hinge"),
    ("set_joint", "window-side-panel"),
    ("remove_joint", "window-side-panel"),
    ("list_joints", "window-side-panel"),
    ("detach_spring", "window-side-panel"),
    ("change_belt", "window-side-panel"),
    ("set_following", "window-side-panel"),
    ("list_devices", "add-device"),
    ("list_components", "add-bearing"),
    ("component_info", "add-bearing"),
    ("device_info", "add-device"),
    ("add_device", "add-device"),
    ("add_enclosure", "add-device"),
    ("fit_device", "add-device"),
    ("check_plug_room", "window-side-panel"),
    ("cut_plug_room", "window-side-panel"),
    ("show_plug_room", "window-side-panel"),
    ("check_fit", "clash-check"),
    ("check_mesh", "file-print"),
    ("check_overhangs", "file-print"),
    ("check_clearance", "file-print"),
    ("check_motion", "file-print"),
    ("ready_to_print", "file-print"),
    ("check_thin_walls", "file-print"),
    ("export", "file-export"),
    ("export_by_colour", "file-export"),
    ("export_blender_script", "file-export"),
    ("list_export_formats", "file-export"),
    ("split_parts", "tool-split"),
    ("put_together", "modify-together"),
    ("assembly_sheet", "print-sheet"),
    ("mirror_parts", "mirror-x"),
    ("arrange_plate", "print-arrange"),
    ("import_mesh", "file-import-mesh"),
    ("set_visibility", "edit-hide"),
    ("animate", "file-record-turntable"),
    ("drawing_sheet", "file-drawing"),
];

/// The commands that open a form, with the command of the API that does it.
#[cfg(test)]
pub fn forms() -> Vec<(&'static str, &'static str)> {
    let library = crate::library::THINGS.iter().filter_map(|t| Some((t.key, crate::library::tool_of(t.key)?)));
    FORMS.iter().map(|f| (f.0, f.1)).chain(library).collect()
}

/// A command as the menus, the ring and the keys use it.
pub struct Command {
    pub icon: &'static str,
    /// For a setting that is on or off: whether it is on.
    pub on: Option<fn(&App) -> bool>,
    pub run: Run,
}

/// The command with this name, wherever it comes from.
pub fn by_key(key: &str) -> Option<Command> {
    if let Some(a) = ACTIONS.iter().find(|a| a.key == key) {
        return Some(Command { icon: a.icon, on: a.on, run: Box::new(a.run) });
    }
    if let Some(t) = TOOLS.iter().find(|t| t.key == key) {
        return Some(Command { icon: t.icon, on: None, run: Box::new(|a, _| a.set_tool(t.tool)) });
    }
    if let Some((name, _, icon)) = FORMS.iter().copied().find(|f| f.0 == key) {
        return Some(Command { icon, on: None, run: Box::new(move |a, _| crate::forms::open(a, name)) });
    }
    let thing = crate::library::THINGS.iter().find(|t| t.key == key)?;
    Some(Command { icon: thing.icon, on: None, run: Box::new(|a, _| crate::forms::open(a, thing.key)) })
}

/// Run a command by name, or say why it cannot be used.
pub fn run(app: &mut App, ctx: &egui::Context, key: &str) {
    if let Some(why) = why_not(app, key) {
        app.toast(why, ToastKind::Info);
    } else if let Some(command) = by_key(key) {
        told(app, key);
        (command.run)(app, ctx);
    }
}

/// Write into the terminal that a command was given. What only looks
/// around, or repeats many times a second, is left out.
pub fn told(app: &mut App, key: &str) {
    if !["look-", "edit-nudge-", "edit-select-", "view-area-", "view-ring", "terminal-"].iter().any(|start| key.starts_with(start)) {
        app.log(crate::terminal::Level::Detail, "log-command", tr(key).trim_end_matches('…'));
    }
}

/// The names of all commands, in the order of the tables.
pub fn all_keys() -> Vec<&'static str> {
    let own = ACTIONS.iter().map(|a| a.key).chain(TOOLS.iter().map(|t| t.key));
    own.chain(FORMS.iter().map(|f| f.0)).chain(crate::library::THINGS.iter().map(|t| t.key)).collect()
}

/// The command of the window that does what this command of the API does.
#[cfg(test)]
pub fn home_of_tool(tool: &str) -> Option<&'static str> {
    let form = FORMS.iter().find(|f| f.1 == tool).map(|f| f.0);
    form.or_else(|| crate::library::thing_of_tool(tool)).or_else(|| COVERED.iter().find(|c| c.0 == tool).map(|c| c.1))
}

/// The key a command has before anyone changes it.
pub fn usual_key(key: &str) -> Shortcut {
    match ACTIONS.iter().find(|a| a.key == key) {
        Some(a) => a.shortcut,
        None => TOOLS.iter().find(|t| t.key == key).and_then(|t| t.shortcut).map(|k| (NONE, k)),
    }
}

/// The key a command has now. An empty text in the settings means none.
pub fn key_of(app: &App, key: &str) -> Shortcut {
    match app.settings.keys.get(key) {
        Some(text) => read_key(text),
        None => usual_key(key),
    }
}

/// A key as it is shown: "Ctrl+," rather than "Ctrl+Comma".
pub fn key_text(ctx: &egui::Context, mods: Modifiers, key: Key) -> String {
    let text = ctx.format_shortcut(&KeyboardShortcut::new(mods, key));
    match key {
        Key::Comma => text.replace(key.name(), ","),
        Key::Period => text.replace(key.name(), "."),
        _ => text,
    }
}

/// "Ctrl+Shift+X", the same on every system, for the settings file.
pub fn write_key(mods: Modifiers, key: Key) -> String {
    let mut text = String::new();
    for (held, name) in [(mods.command || mods.ctrl, "Ctrl+"), (mods.alt, "Alt+"), (mods.shift, "Shift+")] {
        if held {
            text.push_str(name);
        }
    }
    text + key.name()
}

pub fn read_key(text: &str) -> Shortcut {
    let mut mods = NONE;
    let mut rest = text;
    for (name, held) in [("Ctrl+", CMD), ("Alt+", Modifiers::ALT), ("Shift+", Modifiers::SHIFT)] {
        if let Some(after) = rest.strip_prefix(name) {
            mods = mods | held;
            rest = after;
        }
    }
    Key::from_name(rest).map(|k| (mods, k))
}

/// Every command that has a key, those with more held down first: Ctrl+S
/// would otherwise take Ctrl+Shift+S.
pub fn keys(app: &App) -> Vec<(&'static str, Modifiers, Key)> {
    let mut list: Vec<_> = all_keys().into_iter().filter_map(|name| key_of(app, name).map(|(m, k)| (name, m, k))).collect();
    list.sort_by_key(|(_, m, _)| std::cmp::Reverse(u8::from(m.command) + u8::from(m.alt) + u8::from(m.shift)));
    list
}

/// Why the menu item with this locale key cannot be used now, as a short
/// sentence. None when it can.
pub fn why_not(app: &App, key: &str) -> Option<String> {
    let chosen = app.selection.len();
    let (blocked, reason) = match key {
        "edit-undo" => (!app.can_undo(), "why-nothing-to-undo"),
        "edit-redo" => (!app.can_redo(), "why-nothing-to-redo"),
        "edit-steps" => (!app.can_undo() && !app.can_redo() && !app.show_steps, "why-nothing-to-undo"),
        "edit-paste" => (app.clipboard.is_empty(), "why-nothing-copied"),
        "edit-delete" if app.mode == crate::app::Mode::Edit => return crate::edit::why_remove(app),
        "edit-copy" | "edit-cut" | "edit-hide" | "edit-isolate" | "edit-duplicate" | "edit-duplicate-linked" | "edit-delete" | "edit-lock" | "edit-see-through" | "tool-drop" | "props-copies-make" | "mirror-x" | "mirror-y" | "mirror-z" | "turn-x" | "turn-y" | "turn-z" | "modify-circle" | "joint-attach" | "edit-rename" => (chosen == 0, "why-select-any"),
        "edit-nudge-left" | "edit-nudge-right" | "edit-nudge-up" | "edit-nudge-down" => (chosen == 0 && app.mode != crate::app::Mode::Edit, "why-select-any"),
        "edit-select-next" | "edit-select-previous" => (!app.doc.parts.iter().any(|p| p.visible && !p.locked), "why-no-parts"),
        "edit-unlink" => (!app.doc.parts.iter().any(|p| app.selection.contains(&p.id) && p.alike.is_some()), "why-not-linked"),
        key if key.starts_with("path-") => return crate::path_edit::why_not(app, key),
        "modify-made" => return crate::remake::why_not(app),
        "modify-group" => (chosen < 2, "why-select-two"),
        "modify-outline" => (crate::outline::candidate(app).is_none(), "why-no-outline"),
        "modify-ungroup" => (!app.doc.parts.iter().any(|p| app.selection.contains(&p.id) && p.group.is_some()), "why-not-grouped"),
        // Only what was combined can be taken apart.
        "bool-separate" => (!app.doc.parts.iter().any(|p| app.selection.contains(&p.id) && matches!(p.shape, Shape::Group { .. })), "why-not-combined"),
        "bool-union" | "bool-subtract" | "bool-intersect" | "modify-snap" | "modify-cut-clearance" | "joint-ball" | "print-gap-between" => (chosen < 2, "why-select-two"),
        "joint-add-hinge" | "joint-add-slider" | "modify-cut-plane" | "modify-split" | "add-connector" | "add-fan" | "add-pattern" => (chosen != 1, "why-select-one"),
        "modify-cut-seat" => (!crate::components::can_seat(&app.doc), "why-no-component"),
        "file-record-turntable" | "file-record-video" | "file-drawing" | "print-sheet" | "file-export" | "file-export-again" | "file-publish" | "tool-split" | "print-arrange" | "print-parts" | "print-heat" | "modify-follow" | "print-strength" | "mode-edit" => (app.doc.parts.is_empty(), "why-no-parts"),
        "parts-all-hide" | "parts-all-lock" | "parts-all-see-through" => (app.doc.parts.is_empty(), "why-no-parts"),
        "edit-unlock-all" => (!app.doc.parts.iter().any(|p| p.locked), "why-none-locked"),
        "parts-all-solid" => (!app.doc.parts.iter().any(|p| p.see_through), "why-none-see-through"),
        "modify-together" => (!app.doc.parts.iter().any(|p| p.home.is_some()), "why-one-place"),
        "view-apart" => (app.doc.parts.iter().filter(|p| p.visible).count() < 2, "why-two-parts"),
        "view-open" => (!crate::apart::can_open(app), "why-no-lid"),
        "workspace-remove" => (app.settings.workspaces.len() < 2, "why-last-layout"),
        "joint-spring" | "print-run" => (app.doc.joints.is_empty(), "why-no-joints"),
        "joint-link" | "joint-curve" => (app.doc.joints.len() < 2, "why-two-joints"),
        "joint-unlink" => (app.doc.links.is_empty(), "why-no-links"),
        "modify-match-gears" => (crate::gear_match::chosen(app).len() < 2, "why-select-gears"),
        "modify-optimize-train" => (app.doc.parts.iter().filter(|p| matches!(p.shape, Shape::Gear(_))).count() < 2, "why-select-gears"),
        "modify-mount-gears" => (!app.doc.parts.iter().any(|p| gp_kernel::gear_mount::turns(&app.doc, p.id)), "why-nothing-turns"),
        "modify-gear-load" => (gp_kernel::gear_train::pairs(&app.doc).is_empty(), "why-no-train"),
        "add-cam-follower" => (app.doc.joints.is_empty(), "why-no-cam"),
        "tool-clear-marks" => (app.marks.is_empty(), "why-no-marks"),
        "file-recent-clear" => (app.settings.recent.is_empty(), "why-no-recent"),
        "file-open-in-slicer" => (app.slicers.is_empty(), "file-slicer-none"),
        "file-export-project" => (!app.slicers.iter().any(|s| s.project.is_some()), "why-no-project"),
        _ => (false, ""),
    };
    blocked.then(|| tr(reason))
}

/// One thing the search can find and run.
struct Entry {
    /// What it is remembered by in the list of recent commands.
    id: String,
    name: String,
    /// Where it is, in words.
    place: String,
    about: String,
    /// Its name in this language and in English, as compared with the query.
    names: [String; 2],
    /// Everything it is found by, as compared with the query.
    words: String,
    shortcut: Shortcut,
    on: Option<bool>,
    why: Option<String>,
    run: Run,
}

impl Entry {
    /// `name` gives the name in the language with the given code.
    /// `home` is the command or submenu it is found under.
    fn new(lang: &str, home: &str, id: impl Into<String>, name: impl Fn(&str) -> String, run: impl Fn(&mut App, &egui::Context) + 'static) -> Entry {
        let place = if home.is_empty() { tr_in(lang, "cmd-advanced") } else { crate::menus::home(lang, home) };
        let names = [fold(&name(lang)), fold(&name("en"))];
        let words = format!("{} {} {}", names[0], names[1], fold(&place));
        Entry { id: id.into(), name: name(lang), place, about: String::new(), names, words, shortcut: None, on: None, why: None, run: Box::new(run) }
    }

    fn also(mut self, words: &str) -> Entry {
        self.words.push(' ');
        self.words.push_str(&fold(words));
        self
    }

    fn about(mut self, text: &str) -> Entry {
        self.about = text.to_owned();
        self.also(text)
    }

    fn shortcut(mut self, shortcut: Shortcut) -> Entry {
        self.shortcut = shortcut;
        self
    }

    fn on(mut self, on: Option<bool>) -> Entry {
        self.on = on;
        self
    }

    fn why(mut self, why: Option<String>) -> Entry {
        self.why = why;
        self
    }
}

/// Text as the search compares it: small letters, and ё counts as е.
fn fold(text: &str) -> String {
    text.to_lowercase().replace('ё', "е")
}

/// Everything the search can find, named in the given language.
fn entries(app: &App, lang: &str) -> Vec<Entry> {
    // One of several: marked only when it is the one in use.
    let lit = |yes: bool| yes.then_some(true);
    // "Theme: Dark", "Export as: OBJ…": an item with the submenu it is in.
    let under = |menu: &str, item: String| {
        let menu = menu.to_owned();
        move |l: &str| format!("{}: {item}", tr_in(l, &menu))
    };
    let both = |menu: &'static str, key: &'static str| move |l: &str| format!("{}: {}", tr_in(l, menu), tr_in(l, key));
    let specs = gp_kernel::api::tools();
    let mut list = Vec::new();

    for key in all_keys() {
        let Some(command) = by_key(key) else { continue };
        let on = match TOOLS.iter().find(|t| t.key == key) {
            Some(t) => lit(app.tool == t.tool),
            None => command.on.map(|on| on(app)),
        };
        // This one is named after what it changes to.
        let name = if key == "view-four" && app.settings.four_views { "view-single" } else { key };
        let mut entry = Entry::new(lang, key, key, |l| tr_in(l, name), command.run).shortcut(key_of(app, key)).on(on).why(why_not(app, key));
        // A form is also found by the words of what it does.
        let form = FORMS.iter().find(|f| f.0 == key).map(|f| f.1).or_else(|| crate::library::tool_of(key));
        if let Some(spec) = form.and_then(|tool| specs.iter().find(|s| s.name == tool)) {
            let (name, about) = named(lang, spec.name, spec.description);
            entry = entry.about(about).also(&name).also(&label(spec.name)).also(spec.description);
        }
        if key == crate::gear_match::KEY {
            entry = entry.about(&tr_in(lang, "modify-match-gears-about")).also(&tr_in(lang, "match-words"));
        }
        list.push(entry);
    }

    // File: recent projects, slicers, and the formats three ways.
    for path in &app.settings.recent {
        let file = std::path::PathBuf::from(path);
        let name = file.file_name().map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned());
        let why = (!file.exists()).then(|| tr("why-file-missing"));
        list.push(Entry::new(lang, "file-recent", format!("file-recent:{path}"), under("file-recent", name), move |a, _| a.load(&file)).about(path).why(why));
    }
    if app.slicers.is_empty() {
        list.push(Entry::new(lang, "file-open-in-slicer", "file-open-in-slicer", |l| tr_in(l, "file-open-in-slicer"), |_, _| {}).why(why_not(app, "file-open-in-slicer")));
    }
    for (index, slicer) in app.slicers.iter().enumerate() {
        list.push(Entry::new(lang, "file-open-in-slicer", format!("file-open-in-slicer:{}", slicer.name), under("file-open-in-slicer", slicer.name.to_owned()), move |a, _| a.open_in_slicer(index)).about(&tr_in(lang, "file-slicer-hint")));
    }
    // The Export window with something already chosen in it.
    for (_, ext, _) in &FORMATS {
        let upper = ext.to_uppercase();
        let why = || why_not(app, "file-export");
        list.push(Entry::new(lang, "file-export", format!("file-export-as:{ext}"), under("file-export-other", format!("{upper}…")), |a, _| open_with(a, ext, Files::One, false)).about(&tr_in(lang, &format!("format-{ext}"))).why(why()));
        list.push(Entry::new(lang, "file-export", format!("file-export-each:{ext}"), under("file-export-each", upper.clone()), |a, _| open_with(a, ext, Files::PerPart, false)).why(why()));
        list.push(Entry::new(lang, "file-export", format!("file-export-pack:{ext}"), under("file-export-pack", upper), |a, _| open_with(a, ext, Files::PerPart, true)).why(why()));
    }
    list.push(Entry::new(lang, "file-export", "file-export-colours", |l| tr_in(l, "file-export-colours"), |a, _| open_with(a, "stl", Files::PerColour, false)).why(why_not(app, "file-export")));
    let kinds: Vec<_> = app.slicers.iter().filter_map(|s| s.project).collect();
    for kind in &kinds {
        let kind = *kind;
        list.push(Entry::new(lang, "file-export", format!("file-export-project:{}", kind.id()), under("file-export-project", kind.program().to_owned()), move |a, _| open_with(a, kind.id(), Files::One, false)).about(&tr_in(lang, "format-project")).why(why_not(app, "file-export-project")));
    }
    if kinds.is_empty() {
        list.push(Entry::new(lang, "file-export", "file-export-project", |l| tr_in(l, "file-export-project"), |_, _| {}).about(&tr_in(lang, "format-project")).why(why_not(app, "file-export-project")));
    }
    list.push(Entry::new(lang, "file-export", "file-export-blender", |l| tr_in(l, "file-export-blender"), |a, _| open_with(a, crate::exporting::BLENDER, Files::One, false)).about(&tr_in(lang, "format-blender")).why(why_not(app, "file-export")));

    for kind in ViewKind::ALL {
        let on = lit(app.views[app.active_view].kind == kind);
        list.push(Entry::new(lang, "view-kind", kind.key(), |l| tr_in(l, kind.key()), move |a, _| a.views[a.active_view].kind = kind).on(on));
    }
    for step in crate::ui::GRID_STEPS {
        let on = lit(app.settings.snap && app.settings.grid_step == step);
        list.push(Entry::new(lang, "grid-menu", format!("grid-step:{step}"), under("grid-menu", crate::measure!("{step} mm")), move |a, _| a.set_grid(step)).on(on));
    }
    for what in crate::beside::Beside::ALL {
        list.push(Entry::new(lang, "view-beside", what.key(), both("view-beside", what.key()), move |a, _| a.settings.beside = what).on(lit(app.settings.beside == what)));
    }
    list.push(Entry::new(lang, "view-layout", "view-layout-one", both("view-layout", "view-layout-one"), |a, _| a.settings.four_views = false).on(lit(!app.settings.four_views)));
    for layout in ViewLayout::ALL {
        let on = lit(app.settings.four_views && app.settings.view_layout == layout);
        let run = move |a: &mut App, _: &egui::Context| {
            a.settings.view_layout = layout;
            a.settings.four_views = true;
        };
        list.push(Entry::new(lang, "view-layout", layout.key(), both("view-layout", layout.key()), run).on(on));
    }

    // Plugins, each command with the name of its plugin.
    for (p, plugin) in app.plugins.iter().enumerate() {
        for (c, command) in plugin.commands.iter().enumerate() {
            let name = format!("{}: {}", plugin.name, command.title);
            // Scripts run at once; only one program can work at a time.
            let why = (command.script.is_none() && app.plugin_running.is_some()).then(|| tr("plugins-busy"));
            list.push(Entry::new(lang, "menu-plugins", format!("plugin:{name}"), |_| name.clone(), move |a, _| a.run_plugin(p, c)).about(&command.description).why(why));
        }
    }

    // Window: where each piece is, workspaces, themes and languages.
    for module in MODULES {
        let slot = app.settings.dock.slot(module);
        let form = module == crate::dock::Module::Form;
        let mut piece = |key: &'static str, on: Option<bool>, run: Run| {
            list.push(Entry::new(lang, "view-panels", format!("{}:{key}", module.key()), both(module.key(), key), run).on(on));
        };
        for place in Place::SHOWN {
            piece(place.key(), lit(slot.place == place), Box::new(move |a, _| a.settings.dock.put(module, place)));
        }
        if form {
            // It comes and goes with what is being set up.
        } else if slot.place == Place::Hidden {
            piece("dock-show", None, Box::new(move |a, _| a.settings.dock.send_home(module)));
        } else {
            piece("dock-hide", None, Box::new(move |a, _| a.settings.dock.put(module, Place::Hidden)));
        }
        if slot.place.docked() {
            piece(if slot.collapsed { "dock-unfold" } else { "dock-fold" }, None, Box::new(move |a, _| a.settings.dock.toggle_fold(module)));
        }
    }
    for (index, w) in app.settings.workspaces.iter().enumerate() {
        list.push(Entry::new(lang, "workspace", format!("workspace:{}", w.name), under("workspace", w.name.clone()), move |a, _| a.set_workspace(index)).on(lit(app.settings.workspace == index)));
    }
    for theme in &app.themes {
        let id = theme.id.clone();
        list.push(Entry::new(lang, "window-theme", format!("window-theme:{id}"), under("window-theme", theme.name.clone()), move |a, c| a.set_theme(c, &id)).on(lit(app.settings.theme == theme.id)));
    }
    for (code, name, _) in LANGUAGES {
        list.push(Entry::new(lang, "window-language", format!("window-language:{code}"), under("window-language", name.to_owned()), move |a, _| a.set_language(code)).on(lit(app.settings.language == code)));
    }

    // What the window does in its own way can also be done by its raw form,
    // for those who write scripts.
    for spec in specs.iter().filter(|s| COVERED.iter().any(|c| c.0 == s.name)) {
        let tool = spec.name;
        let (_, about) = named(lang, tool, spec.description);
        let entry = Entry::new(lang, "", format!("form:{tool}"), |l| format!("{}…", named(l, tool, "").0), move |a, _| open_form(a, tool, &json!({})));
        list.push(entry.about(about).also(&label(tool)).also(spec.description));
    }
    list
}

/// How well a name answers the query; less is better.
fn rank(name: &str, query: &str) -> u8 {
    let name = name.trim_end_matches('…');
    if name == query.trim_end_matches('…') {
        0
    } else if name.starts_with(query) {
        1
    } else if name.split(|c: char| !c.is_alphanumeric()).any(|w| w == query) {
        2
    } else if name.contains(query) {
        3
    } else if query.split_whitespace().all(|w| name.contains(w)) {
        4
    } else {
        5
    }
}

/// The entries that have every word of the query, best match first.
fn find(list: &[Entry], query: &str) -> Vec<usize> {
    let query = fold(query.trim());
    let mut found: Vec<usize> = (0..list.len()).filter(|i| query.split_whitespace().all(|w| list[*i].words.contains(w))).collect();
    found.sort_by_key(|i| list[*i].names.iter().map(|n| rank(n, &query)).min());
    found
}

/// What an empty search shows: the commands used lately, then the drawing
/// tools and the libraries. Also how many of them are recent.
fn suggestions(app: &App, list: &[Entry]) -> (Vec<usize>, usize) {
    let at = |id: &str| list.iter().position(|e| e.id == id);
    let mut rows: Vec<usize> = app.settings.recent_commands.iter().filter_map(|id| at(id)).collect();
    let recent = rows.len();
    let drawing = TOOLS.iter().filter(|t| t.group > 0).map(|t| t.key);
    for row in drawing.chain(["library-open", "add-gear", "add-bolt", "add-device"]).filter_map(at) {
        if !rows.contains(&row) {
            rows.push(row);
        }
    }
    (rows, recent)
}

/// Run what was chosen and remember it. Does nothing if it cannot run now.
fn choose(app: &mut App, ctx: &egui::Context, entry: &Entry) -> bool {
    if entry.why.is_some() {
        return false;
    }
    app.command.open = false;
    // Opening the search from the search is not worth remembering.
    if entry.id != "help-commands" {
        let recent = &mut app.settings.recent_commands;
        recent.retain(|id| *id != entry.id);
        recent.insert(0, entry.id.clone());
        recent.truncate(RECENT);
    }
    (entry.run)(app, ctx);
    true
}

/// `add_planetary_gears` → "Add planetary gears".
fn label(name: &str) -> String {
    let mut s = name.replace('_', " ");
    if let Some(first) = s.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    s
}

/// Names and short descriptions of the commands in Russian.
fn russian() -> &'static HashMap<&'static str, (&'static str, &'static str)> {
    static NAMES: OnceLock<HashMap<&'static str, (&'static str, &'static str)>> = OnceLock::new();
    NAMES.get_or_init(|| {
        crate::i18n::parse(include_str!("../locales/commands.ru.txt")).into_iter().filter_map(|(tool, text)| {
            let (name, about) = text.split_once('|')?;
            Some((tool, (name.trim(), about.trim())))
        }).collect()
    })
}

/// A command's name and what it does, in the given language.
fn named(lang: &str, tool: &str, about: &'static str) -> (String, &'static str) {
    match russian().get(tool) {
        Some((name, text)) if lang == "ru" => ((*name).to_string(), text),
        _ => (label(tool), about),
    }
}

fn title(tool: &str) -> String {
    named(crate::i18n::language(), tool, "").0
}

fn kind_of(name: &str, prop: &Value) -> Kind {
    let about = prop["description"].as_str().unwrap_or("");
    match prop["type"].as_str().unwrap_or("") {
        _ if prop["enum"].is_array() => Kind::Choice,
        "number" => Kind::Number,
        "integer" => Kind::Integer,
        "boolean" => Kind::Flag,
        "string" if name == "folder" => Kind::Folder,
        "string" if name == "path" || about.starts_with("Absolute path") => Kind::File,
        "string" => Kind::Text,
        "array" if prop["items"]["type"] == "integer" => Kind::Ids,
        "array" if prop["items"]["type"] == "number" && prop["maxItems"] == 3 => Kind::Vec3,
        _ => Kind::Json,
    }
}

fn as_text(kind: Kind, v: &Value) -> String {
    match (kind, v) {
        (Kind::Vec3 | Kind::Ids, Value::Array(items)) => items.iter().map(ToString::to_string).collect::<Vec<_>>().join(", "),
        (_, Value::String(s)) => s.clone(),
        (_, v) => v.to_string(),
    }
}

/// Open the form for one command, with some inputs already filled in.
pub fn open_form(app: &mut App, tool: &str, defaults: &Value) {
    if let Some(form) = make_form(app, tool, defaults) {
        app.command.form = Some(form);
        app.command.open = false;
    }
}

pub fn make_form(app: &App, tool: &str, defaults: &Value) -> Option<Form> {
    let spec = gp_kernel::api::tools().into_iter().find(|t| t.name == tool)?;
    let required: Vec<&str> = spec.input_schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let mut inputs: Vec<Input> = spec.input_schema["properties"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, prop)| {
            let kind = kind_of(name, prop);
            let given = defaults.get(name);
            let mut input = Input {
                name: name.clone(),
                about: prop["description"].as_str().unwrap_or("").to_string(),
                kind,
                required: required.contains(&name.as_str()),
                text: given.map(|v| as_text(kind, v)).unwrap_or_default(),
                choice: match given {
                    Some(Value::Bool(true)) => 1,
                    Some(Value::Bool(false)) => 2,
                    _ => 0,
                },
                options: prop["enum"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_owned)).collect(),
            };
            // What is selected is what the command most likely means.
            if input.text.is_empty() && !app.selection.is_empty() {
                if kind == Kind::Ids && name == "tools" {
                    // The first part is what they are cut from.
                    input.text = app.selection[1..].iter().map(ToString::to_string).collect::<Vec<_>>().join(", ");
                } else if kind == Kind::Ids && (input.required || name == "ids") {
                    input.text = app.selection.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ");
                } else if kind == Kind::Integer && input.required && ["part", "body", "id", "a", "ball_part"].contains(&name.as_str()) {
                    input.text = app.selection[0].to_string();
                } else if let (Kind::Integer, true, Some(second)) = (kind, ["to", "b", "socket_part"].contains(&name.as_str()), app.selection.get(1)) {
                    input.text = second.to_string();
                }
            }
            input
        })
        .collect();
    inputs.sort_by_key(|i| !i.required);
    Some(Form { tool: spec.name, about: named(crate::i18n::language(), spec.name, spec.description).1, reads: spec.read_only, inputs, result: String::new() })
}

fn numbers(text: &str) -> Option<Vec<f64>> {
    text.split(|c: char| c == ',' || c == ';' || c.is_whitespace()).filter(|s| !s.is_empty()).map(|s| s.parse().ok()).collect()
}

/// The inputs as the command's arguments, or the name of the input that
/// cannot be read.
fn arguments(form: &Form) -> Result<Value, String> {
    let mut args = Map::new();
    for input in &form.inputs {
        let text = input.text.trim();
        let value = match input.kind {
            Kind::Flag => match input.choice {
                1 => Some(json!(true)),
                2 => Some(json!(false)),
                _ => None,
            },
            _ if text.is_empty() => None,
            Kind::Number => Some(json!(text.replace(',', ".").parse::<f64>().map_err(|_| input.name.clone())?)),
            Kind::Integer => Some(json!(text.parse::<i64>().map_err(|_| input.name.clone())?)),
            Kind::Vec3 => Some(json!(numbers(text).filter(|n| n.len() == 3).ok_or_else(|| input.name.clone())?)),
            Kind::Ids => Some(json!(numbers(text).filter(|n| n.iter().all(|v| *v >= 0.0 && v.fract() == 0.0)).ok_or_else(|| input.name.clone())?.iter().map(|n| *n as u64).collect::<Vec<_>>())),
            Kind::Json => Some(serde_json::from_str(text).map_err(|_| input.name.clone())?),
            Kind::Text | Kind::File | Kind::Folder | Kind::Choice => Some(json!(text)),
        };
        match value {
            Some(v) => {
                args.insert(input.name.clone(), v);
            }
            None if input.required => return Err(input.name.clone()),
            None => {}
        }
    }
    Ok(Value::Object(args))
}

fn browse(tool: &str, input: &Input) -> Option<String> {
    let dialog = rfd::FileDialog::new();
    let picked = if input.kind == Kind::Folder {
        dialog.pick_folder()
    } else if tool.starts_with("import") {
        dialog.pick_file()
    } else {
        // The description names the kind of file: "ending in .gif".
        let ext: Vec<String> = input.about.split(|c: char| !(c.is_ascii_alphanumeric() || c == '.')).filter(|w| w.starts_with('.') && w.len() > 2).map(|w| w.trim_matches('.').to_string()).collect();
        match ext.first() {
            Some(first) => dialog.add_filter(first.to_uppercase(), &ext).set_file_name(format!("{}.{first}", tr("untitled"))).save_file(),
            None => dialog.save_file(),
        }
    };
    picked.map(|p| p.display().to_string())
}

/// One row of the search: the name, where it is or why it cannot be used,
/// and its key.
fn row(ui: &mut Ui, entry: &Entry, chosen: bool) -> egui::Response {
    let mark = match entry.on {
        Some(true) => format!("{}  ", icon::CHECK),
        Some(false) => format!("{}  ", icon::SQUARE),
        None => String::new(),
    };
    let note = entry.why.as_ref().unwrap_or(&entry.place);
    let mut button = egui::Button::selectable(chosen, (format!("{mark}{}", entry.name), RichText::new(note).weak().small())).truncate();
    if let Some((mods, key)) = entry.shortcut {
        button = button.shortcut_text(key_text(ui.ctx(), mods, key));
    }
    let row = ui.add_enabled(entry.why.is_none(), button);
    match &entry.why {
        Some(why) => row.on_disabled_hover_text(why),
        None if entry.about.is_empty() => row,
        None => row.on_hover_text(&entry.about),
    }
}

/// The search box and what it found.
fn search(app: &mut App, ctx: &egui::Context, frame: egui::Frame) {
    let list = entries(app, crate::i18n::language());
    let mut run = None;
    let mut close = false;
    // In a small window, as at a large interface size, it is all in sight.
    let room = ctx.content_rect();
    let top = if room.height() < 560.0 { 40.0 } else { 90.0 };
    egui::Window::new("command-search").title_bar(false).frame(frame).resizable(false).collapsible(false).anchor(egui::Align2::CENTER_TOP, [0.0, top]).show(ctx, |ui| {
        ui.set_width(560.0f32.min(room.width() - 60.0));
        let field = ui.add(egui::TextEdit::singleline(&mut app.command.query).hint_text(tr("cmd-hint")).desired_width(f32::INFINITY)).accessible_name(tr("find-command"));
        // The keyboard stays in the search while it is open.
        field.request_focus();
        app.command.focus = false;
        if field.changed() {
            app.command.cursor = 0;
        }
        let empty = app.command.query.trim().is_empty();
        let (rows, recent) = if empty { suggestions(app, &list) } else { (find(&list, &app.command.query), 0) };
        let (up, down, enter, esc) = ui.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown), i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        if !rows.is_empty() {
            let last = rows.len() - 1;
            if down {
                app.command.cursor = (app.command.cursor + 1).min(last);
            }
            if up {
                app.command.cursor = app.command.cursor.saturating_sub(1);
            }
            app.command.cursor = app.command.cursor.min(last);
            // The keys stay in the search, so the row they point at is said.
            if up || down {
                let entry = &list[rows[app.command.cursor]];
                let words = match &entry.why {
                    Some(why) => format!("{}. {why}", entry.name),
                    None => format!("{}. {}", entry.name, entry.place),
                };
                crate::access::say(app, words);
            }
        }
        close = esc;
        ui.add_space(4.0);
        egui::ScrollArea::vertical().max_height((room.height() - top - 110.0).clamp(120.0, 360.0)).auto_shrink([false, true]).show(ui, |ui| {
            ui.with_layout(Layout::top_down_justified(Align::LEFT), |ui| {
                if rows.is_empty() {
                    ui.label(RichText::new(tr("cmd-none")).weak());
                }
                for (i, index) in rows.iter().enumerate() {
                    if empty && i == recent {
                        ui.label(RichText::new(tr("cmd-start")).weak().small());
                    } else if empty && i == 0 {
                        ui.label(RichText::new(tr("cmd-recent")).weak().small());
                    }
                    let chosen = i == app.command.cursor;
                    let row = row(ui, &list[*index], chosen);
                    if chosen && (up || down) {
                        row.scroll_to_me(None);
                    }
                    if row.clicked() || (chosen && enter) {
                        run = Some(*index);
                    }
                }
            });
        });
    });
    let ran = run.is_some_and(|index| choose(app, ctx, &list[index]));
    if close && !ran {
        app.command.open = false;
    }
}

/// The search box and the command form, drawn over everything else.
pub fn show(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let frame = app.skin.window();
    if app.command.open {
        search(app, &ctx, frame);
    }

    let Some(mut form) = app.command.form.take() else { return };
    let mut open = !ctx.input(|i| i.key_pressed(Key::Escape));
    let mut done = false;
    egui::Window::new(format!("{}  {}: {}", icon::TERMINAL_WINDOW, tr("cmd-advanced"), title(form.tool))).id(egui::Id::unique("command-form")).frame(frame).collapsible(false).resizable(false).open(&mut open).pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center()).show(&ctx, |ui| {
        crate::access::kept(ui, "command-form", |ui| {
            ui.set_max_width(460.0f32.min(ui.ctx().content_rect().width() - 60.0));
            done = form_body(app, ui, &mut form);
        });
    });
    if open && !done {
        app.command.form = Some(form);
    }
}

/// The inputs of a command, its result and its button. True once it has
/// been done and there is no more to do with it.
pub fn form_body(app: &mut App, ui: &mut Ui, form: &mut Form) -> bool {
    let mut run = false;
    let mut done = false;
    ui.label(RichText::new(form.about).weak());
    ui.add_space(6.0);
    let room = ui.ctx().content_rect().height();
    egui::ScrollArea::vertical().max_height((room - 330.0).clamp(120.0, 380.0)).show(ui, |ui| {
        egui::Grid::new("command-inputs").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
            for input in &mut form.inputs {
                let name = label(&input.name);
                let label = if input.required { RichText::new(format!("{name} *")).strong() } else { RichText::new(name) };
                ui.label(label).on_hover_text(input.about.as_str());
                ui.horizontal(|ui| match input.kind {
                    Kind::Flag => {
                        for (value, key) in [(0, "cmd-default"), (1, "cmd-yes"), (2, "cmd-no")] {
                            ui.selectable_value(&mut input.choice, value, tr(key));
                        }
                    }
                    Kind::Choice => {
                        let shown = if input.text.is_empty() { tr("cmd-default") } else { input.text.clone() };
                        egui::ComboBox::from_id_salt(("command-choice", input.name.as_str())).width(150.0).selected_text(shown).show_ui(ui, |ui| {
                            if !input.required {
                                ui.selectable_value(&mut input.text, String::new(), tr("cmd-default"));
                            }
                            for option in input.options.iter().filter(|o| !o.is_empty()) {
                                ui.selectable_value(&mut input.text, option.clone(), option.as_str());
                            }
                        }).response.on_hover_text(input.about.as_str());
                    }
                    Kind::File | Kind::Folder => {
                        ui.add(egui::TextEdit::singleline(&mut input.text).desired_width(200.0));
                        if ui.button(tr("cmd-browse")).clicked() {
                            if let Some(path) = browse(form.tool, input) {
                                input.text = path;
                            }
                        }
                    }
                    kind => {
                        let hint = match kind {
                            Kind::Vec3 => "x, y, z",
                            Kind::Ids => "1, 2, 3",
                            Kind::Json if input.about.contains("[[") => "[[0, 0, 0], [10, 0, 0]]",
                            Kind::Json => "[\"a\", \"b\"]",
                            _ => "",
                        };
                        ui.add(egui::TextEdit::singleline(&mut input.text).hint_text(hint).desired_width(if matches!(kind, Kind::Number | Kind::Integer) { 90.0 } else { 240.0 })).on_hover_text(input.about.as_str());
                    }
                });
                ui.end_row();
            }
        });
    });
    if !form.result.is_empty() {
        ui.add_space(6.0);
        ui.label(RichText::new(tr("cmd-result")).weak().small());
        egui::ScrollArea::vertical().id_salt("command-result").max_height((room - 380.0).clamp(60.0, 180.0)).show(ui, |ui| {
            ui.add(egui::TextEdit::multiline(&mut form.result.as_str()).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY));
        });
    }
    ui.add_space(8.0);
    if form.inputs.iter().any(|i| i.required) {
        ui.add(egui::Label::new(RichText::new(tr("cmd-required")).weak().small()).wrap());
        ui.add_space(4.0);
    }
    let does = if form.reads {
        "cmd-run"
    } else if form.tool.starts_with("add_") || form.tool.starts_with("import_") {
        "fastener-add"
    } else {
        "cmd-apply"
    };
    if crate::ui::primary_button(ui, &app.skin, &tr(does)).clicked() {
        run = true;
    }
    if run {
        match arguments(form) {
            Err(name) => app.toast(trf("cmd-bad-input", &[&label(&name)]), ToastKind::Bad),
            Ok(args) => {
                let before = app.doc.clone();
                if let Some(answer) = app.run_command(form.tool, args) {
                    if form.tool.starts_with("add_") {
                        crate::panels::group_new(app, &before, &title(form.tool));
                    }
                    form.result = serde_json::to_string_pretty(&answer).unwrap_or_default();
                    if !form.reads {
                        // Done: a second Apply would do it twice.
                        app.toast(trf("cmd-done", &[&title(form.tool)]), ToastKind::Good);
                        done = true;
                    }
                }
            }
        }
    }
    done
}

/// Ctrl+K opens the search with the keyboard in it.
pub fn toggle(app: &mut App) {
    app.command.open = !app.command.open;
    app.command.focus = app.command.open;
    app.command.query.clear();
    app.command.cursor = 0;
}

#[cfg(test)]
pub mod tests {
    use super::*;

    #[test]
    fn every_window_command_has_a_name_and_every_tool_gets_inputs() {
        for c in ACTIONS {
            assert_ne!(tr(c.key), c.key, "no text for {}", c.key);
        }
        for spec in gp_kernel::api::tools() {
            for (name, prop) in spec.input_schema["properties"].as_object().unwrap() {
                // Every input has a kind the form can show.
                let _ = kind_of(name, prop);
            }
        }
        assert_eq!(label("add_planetary_gears"), "Add planetary gears");
        // Every command the search offers has a Russian name, and no name is left over.
        let offered: Vec<&str> = gp_kernel::api::tools().iter().map(|t| t.name).filter(|n| !HIDDEN.contains(n)).collect();
        let missing: Vec<&&str> = offered.iter().filter(|n| !russian().contains_key(**n)).collect();
        assert!(missing.is_empty(), "no Russian name for {missing:?}");
        let extra: Vec<&&str> = russian().keys().filter(|n| !offered.contains(*n)).collect();
        assert!(extra.is_empty(), "Russian names for unknown commands {extra:?}");
        // An input with a fixed set of values becomes a drop-down.
        let tools = gp_kernel::api::tools();
        let cam = tools.iter().find(|t| t.name == "add_cam").unwrap();
        assert!(kind_of("kind", &cam.input_schema["properties"]["kind"]) == Kind::Choice);
    }

    #[test]
    fn inputs_become_arguments() {
        let input = |name: &str, kind, required, text: &str, choice| Input { name: name.into(), about: String::new(), kind, required, text: text.into(), choice, options: Vec::new() };
        let mut form = Form {
            tool: "x",
            about: "",
            reads: true,
            inputs: vec![
                input("size", Kind::Number, true, "2,5", 0),
                input("teeth", Kind::Integer, false, "12", 0),
                input("position", Kind::Vec3, false, "1 2, 3", 0),
                input("ids", Kind::Ids, false, "4, 5", 0),
                input("grille", Kind::Flag, false, "", 2),
                input("points", Kind::Json, false, "[[0,0,0],[1,0,0]]", 0),
                input("name", Kind::Text, false, "", 0),
            ],
            result: String::new(),
        };
        assert_eq!(arguments(&form).unwrap(), json!({"size": 2.5, "teeth": 12, "position": [1.0, 2.0, 3.0], "ids": [4, 5], "grille": false, "points": [[0, 0, 0], [1, 0, 0]]}));
        form.inputs[0].text.clear();
        assert_eq!(arguments(&form), Err("size".to_string()));
        form.inputs[0].text = "5".into();
        form.inputs[2].text = "1, 2".into();
        assert_eq!(arguments(&form), Err("position".to_string()));
    }

    /// An app in a folder of its own, with one plugin, slicer and recent file.
    pub fn app(name: &str) -> (App, egui::Context) {
        let dir = std::env::temp_dir().join(format!("mechwright-command-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ctx = egui::Context::default();
        let settings = crate::app::Settings { language: "en".into(), autosave: false, recent: vec!["/nowhere/clock.gpb".into()], ..Default::default() };
        let mut app = App::build(&ctx, false, dir, settings);
        app.slicers = vec![crate::slicers::Slicer { name: "OrcaSlicer", exe: "orca".into(), project: Some(crate::slicing::Kind::Orca) }];
        app.plugins = vec![crate::plugins::Plugin { name: "Honeycomb".into(), commands: vec![crate::plugins::Command { title: "Fill with cells".into(), ..Default::default() }], ..Default::default() }];
        (app, ctx)
    }

    fn cubes(app: &mut App, count: usize) {
        for i in 0..count {
            app.run_command("add_box", json!({"width": 10, "depth": 10, "height": 10, "position": [i * 20, 0, 0]})).unwrap();
        }
        app.selection.clear();
    }

    #[test]
    fn every_command_is_found_by_its_name_and_says_where_it_is() {
        let (mut app, _) = app("names");
        let mut keys = all_keys();
        assert!(keys.len() > 100);
        keys.extend(ViewKind::ALL.iter().map(|k| k.key()));
        for lang in ["en", "ru"] {
            // The item that changes the number of views has a name for each state.
            for four in [false, true] {
                app.settings.four_views = four;
                let list = entries(&app, lang);
                for key in &keys {
                    let entry = list.iter().find(|e| e.id == *key).unwrap_or_else(|| panic!("{key} is not in the search"));
                    assert!(!entry.place.is_empty(), "{key} does not say where it is");
                    assert_eq!(entry.shortcut, key_of(&app, key), "the key of {key}");
                    let name = if *key == "view-four" && four { "view-single" } else { key };
                    for query in [tr_in(lang, name), tr_in("en", name)] {
                        assert!(find(&list, &query).iter().any(|i| list[*i].id == *key), "{query} does not find {key} ({lang})");
                    }
                }
            }
        }
        // The raw forms of what the window does itself are marked.
        let list = entries(&app, "en");
        assert!(list.iter().filter(|e| e.id.starts_with("form:")).all(|e| e.place == "Advanced"));
    }

    #[test]
    fn what_submenus_list_is_found_too() {
        let (app, _) = app("lists");
        for lang in ["en", "ru"] {
            let list = entries(&app, lang);
            let ids = |query: &str| find(&list, query).into_iter().map(|i| list[i].id.as_str()).collect::<Vec<_>>();
            let has = |query: &str, id: String| assert!(ids(query).contains(&id.as_str()), "{query} does not find {id} ({lang})");
            for theme in &app.themes {
                has(&theme.name, format!("window-theme:{}", theme.id));
            }
            for (code, name, _) in LANGUAGES {
                has(name, format!("window-language:{code}"));
            }
            for (_, ext, _) in &FORMATS {
                has(&tr_in(lang, "file-export-each"), format!("file-export-each:{ext}"));
                has(&format!("{} {ext}", tr_in(lang, "file-export-pack")), format!("file-export-pack:{ext}"));
                has(&format!("{}…", ext.to_uppercase()), format!("file-export-as:{ext}"));
            }
            for module in MODULES {
                for place in Place::SHOWN {
                    has(&format!("{} {}", tr_in(lang, module.key()), tr_in("en", place.key())), format!("{}:{}", module.key(), place.key()));
                }
            }
            has("orcaslicer", "file-open-in-slicer:OrcaSlicer".into());
            has("clock", "file-recent:/nowhere/clock.gpb".into());
            has("fill with cells", "plugin:Honeycomb: Fill with cells".into());
            // The tool comes before the commands that only mention it.
            assert_eq!(ids("box")[0], "tool-box");
            assert_eq!(ids(&tr_in(lang, "tool-text"))[0], "tool-text");
            // No two entries share an id, or the recent ones could mix them up.
            let mut all: Vec<&str> = list.iter().map(|e| e.id.as_str()).collect();
            let count = all.len();
            all.sort_unstable();
            all.dedup();
            assert_eq!(all.len(), count);
        }
        // With no slicer the item is still there and says why.
        let mut app = app;
        app.slicers.clear();
        let list = entries(&app, "en");
        let row = find(&list, "open in slicer")[0];
        assert_eq!(list[row].why, Some(tr("file-slicer-none")));
    }

    #[test]
    fn items_say_why_they_cannot_be_used() {
        let (mut app, ctx) = app("why");
        let any = ["edit-copy", "edit-cut", "edit-hide", "edit-isolate", "edit-duplicate", "edit-delete", "edit-lock", "tool-drop"];
        let two = ["bool-union", "bool-subtract", "bool-intersect"];
        let one = ["joint-add-hinge", "joint-add-slider"];
        let parts = ["file-record-turntable", "file-record-video", "file-drawing", "file-export", "file-export-again", "tool-split"];
        let all = |app: &App, keys: &[&str], reason: Option<&str>| {
            for key in keys {
                assert_eq!(why_not(app, key), reason.map(tr), "{key}");
            }
        };
        all(&app, &any, Some("why-select-any"));
        all(&app, &two, Some("why-select-two"));
        all(&app, &one, Some("why-select-one"));
        all(&app, &parts, Some("why-no-parts"));
        all(&app, &["edit-undo"], Some("why-nothing-to-undo"));
        all(&app, &["edit-redo"], Some("why-nothing-to-redo"));
        all(&app, &["edit-paste"], Some("why-nothing-copied"));
        all(&app, &["tool-clear-marks"], Some("why-no-marks"));
        all(&app, &["file-new", "file-print", "edit-select-all", "edit-show-all", "tool-measure", "file-recent-clear"], None);

        cubes(&mut app, 2);
        app.end_frame(&ctx);
        all(&app, &parts, None);
        all(&app, &["edit-undo"], None);
        app.selection = vec![app.doc.parts[0].id];
        all(&app, &any, None);
        all(&app, &one, None);
        all(&app, &two, Some("why-select-two"));
        app.copy_selection();
        app.select_all();
        app.marks.push(Default::default());
        all(&app, &two, None);
        all(&app, &one, Some("why-select-one"));
        all(&app, &["edit-paste", "tool-clear-marks"], None);
        app.undo();
        all(&app, &["edit-redo"], None);
        app.settings.recent.clear();
        all(&app, &["file-recent-clear"], Some("why-no-recent"));
    }

    #[test]
    fn arranging_and_mirroring_keep_parts_on_the_plate_and_selected() {
        let (mut app, ctx) = app("arrange");
        cubes(&mut app, 4);
        app.end_frame(&ctx);
        app.build_parts();
        run(&mut app, &ctx, "print-arrange");
        let (lo, hi) = app.scene.bounds(&app.doc, None).unwrap();
        assert!((lo.x + hi.x).abs() < 1e-6 && (lo.y + hi.y).abs() < 1e-6, "in the middle of the plate: {lo} {hi}");
        // Only the selected parts move, to a place that is free.
        let ids: Vec<_> = app.doc.parts.iter().map(|p| p.id).collect();
        app.selection = ids[..2].to_vec();
        let still = app.doc.parts[3].transform;
        run(&mut app, &ctx, "print-arrange");
        assert_eq!(app.doc.parts[3].transform, still);
        let (moved, _) = app.scene.bounds(&app.doc, Some(&ids[..2])).unwrap();
        let (_, others) = app.scene.bounds(&app.doc, Some(&ids[2..])).unwrap();
        assert!(moved.x > others.x, "{moved} stands in {others}");
        run(&mut app, &ctx, "mirror-x");
        assert_eq!((app.doc.parts.len(), app.selection.len()), (4, 2));
        // What cannot run says why instead.
        app.selection.clear();
        run(&mut app, &ctx, "mirror-x");
        assert_eq!(app.toasts.last().map(|t| t.text.clone()), Some(tr("why-select-any")));
    }

    #[test]
    fn choosing_runs_the_command_and_remembers_it() {
        let (mut app, ctx) = app("recent");
        let pick = |app: &mut App, id: &str| {
            let list = entries(app, "en");
            app.command.open = true;
            choose(app, &ctx, list.iter().find(|e| e.id == id).unwrap())
        };
        // Nothing used yet: the drawing tools, and no file commands.
        let list = entries(&app, "en");
        let (rows, recent) = suggestions(&app, &list);
        assert_eq!((list[rows[0]].id.as_str(), recent), ("tool-wall", 0));
        assert!(rows.iter().all(|r| !list[*r].id.starts_with("file-")));
        // What cannot run does nothing and leaves the search open.
        cubes(&mut app, 2);
        assert!(!pick(&mut app, "edit-delete"));
        assert!(app.command.open && app.doc.parts.len() == 2 && app.settings.recent_commands.is_empty());
        assert!(!pick(&mut app, "file-recent:/nowhere/clock.gpb"));

        assert!(pick(&mut app, "tool-cylinder"));
        assert!(!app.command.open && app.tool == crate::app::Tool::Cylinder);
        let grid = app.settings.show_grid;
        assert!(pick(&mut app, "view-grid"));
        assert_eq!(app.settings.show_grid, !grid);
        assert_eq!(entries(&app, "en").iter().find(|e| e.id == "view-grid").unwrap().on, Some(!grid));
        assert!(pick(&mut app, "add-gear") && app.form.as_ref().is_some_and(|f| f.key == "add-gear"));
        assert!(pick(&mut app, "add-cam") && app.form.as_ref().is_some_and(|f| f.key == "add-cam"));
        assert!(!pick(&mut app, "modify-circle"), "nothing is selected");
        assert!(make_form(&app, "add_cam", &crate::forms_table::usual("add-cam")).unwrap().inputs.iter().any(|i| i.name == "lift" && i.text == "5"));
        assert!(pick(&mut app, "tool-cylinder"));
        assert_eq!(app.settings.recent_commands, ["tool-cylinder", "add-cam", "add-gear", "view-grid"]);
        let list = entries(&app, "en");
        let (rows, recent) = suggestions(&app, &list);
        assert_eq!((list[rows[0]].id.as_str(), recent), ("tool-cylinder", 4));
        assert_eq!(rows.iter().filter(|r| list[**r].id == "tool-cylinder").count(), 1);
        for kind in ViewKind::ALL {
            assert!(pick(&mut app, kind.key()));
        }
        assert!(pick(&mut app, "tool-box") && pick(&mut app, "help-commands"));
        assert_eq!(app.settings.recent_commands.len(), RECENT);
        assert_eq!(app.settings.recent_commands[0], "tool-box");
        assert!(app.command.open, "the search opens again");
    }

    #[test]
    fn the_search_is_drawn_and_runs_what_is_typed() {
        let (mut app, ctx) = app("drawn");
        toggle(&mut app);
        let frame = |app: &mut App, events: Vec<egui::Event>| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0))), events, ..Default::default() };
            ctx.run_ui(input, |ui| show(app, ui)).textures_delta.clear();
        };
        frame(&mut app, Vec::new());
        frame(&mut app, vec![egui::Event::Text("sphere".into())]);
        frame(&mut app, Vec::new());
        assert_eq!(app.command.query, "sphere");
        let enter = egui::Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        frame(&mut app, vec![enter]);
        assert!(!app.command.open);
        assert!(app.tool == crate::app::Tool::Sphere);
    }
}
