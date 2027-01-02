//! Application state and every command the interface can trigger. Views only
//! call methods here; nothing in the interface edits files directly.

use std::path::{Path, PathBuf};

use eframe::egui;
use gp_kernel::gears::{GearKind, GearSpec};
use gp_kernel::glam::{DMat4, DQuat, DVec3};
use gp_kernel::mesh::BoolOp;
use gp_kernel::profile::Profile;
use gp_kernel::scene::{Document, Id, JointKind};
use gp_kernel::shape::{Fill, Shape, Transform};
use gp_kernel::{TriMesh, export, licence};
use serde::{Deserialize, Serialize};

use crate::camera::{Camera, ViewKind};
use crate::fonts::SystemFonts;
use crate::i18n::{self, tr, trf};
use crate::model::Scene;
use crate::past::{self, Past, Step};
use crate::saving;
use crate::skin::Skin;
use crate::terminal::Level;

pub const FILE_EXT: &str = "gpb";
const UNDO_LIMIT: usize = 200;
/// The window goes on being drawn for so long after something happened, s.
const AWAKE: f64 = 0.4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Select,
    Lasso,
    Rect,
    Circle,
    Polygon,
    Wall,
    Pen,
    Box,
    Cylinder,
    Cone,
    Sphere,
    Ellipsoid,
    Pyramid,
    Prism,
    Text,
    Measure,
}

pub struct ToolInfo {
    pub tool: Tool,
    pub icon: &'static str,
    /// Translation key of the name; `-hint` appended gives the status text.
    pub key: &'static str,
    pub shortcut: Option<egui::Key>,
    /// Tools are shown in groups separated by a line.
    pub group: u8,
}

use egui::Key;
use egui_phosphor::regular as icon;

/// The one list of tools: the toolbar, the Add menu, the shortcuts and the
/// status hints are all generated from it.
pub const TOOLS: &[ToolInfo] = &[
    ToolInfo { tool: Tool::Select, icon: icon::CURSOR, key: "tool-select", shortcut: Some(Key::V), group: 0 },
    ToolInfo { tool: Tool::Lasso, icon: icon::LASSO, key: "tool-lasso", shortcut: Some(Key::Q), group: 0 },
    ToolInfo { tool: Tool::Measure, icon: icon::RULER, key: "tool-measure", shortcut: Some(Key::M), group: 0 },
    ToolInfo { tool: Tool::Wall, icon: icon::LINE_SEGMENTS, key: "tool-wall", shortcut: Some(Key::L), group: 1 },
    ToolInfo { tool: Tool::Rect, icon: icon::RECTANGLE, key: "tool-rect", shortcut: Some(Key::R), group: 1 },
    ToolInfo { tool: Tool::Circle, icon: icon::CIRCLE, key: "tool-circle", shortcut: Some(Key::C), group: 1 },
    ToolInfo { tool: Tool::Polygon, icon: icon::POLYGON, key: "tool-polygon", shortcut: Some(Key::O), group: 1 },
    ToolInfo { tool: Tool::Pen, icon: icon::PEN_NIB, key: "tool-pen", shortcut: Some(Key::P), group: 1 },
    ToolInfo { tool: Tool::Box, icon: icon::CUBE, key: "tool-box", shortcut: Some(Key::B), group: 2 },
    ToolInfo { tool: Tool::Cylinder, icon: icon::CYLINDER, key: "tool-cylinder", shortcut: Some(Key::Y), group: 2 },
    ToolInfo { tool: Tool::Sphere, icon: icon::SPHERE, key: "tool-sphere", shortcut: Some(Key::S), group: 2 },
    ToolInfo { tool: Tool::Ellipsoid, icon: icon::EGG, key: "tool-ellipsoid", shortcut: None, group: 2 },
    ToolInfo { tool: Tool::Cone, icon: icon::TRIANGLE, key: "tool-cone", shortcut: None, group: 2 },
    ToolInfo { tool: Tool::Pyramid, icon: icon::PERSPECTIVE, key: "tool-pyramid", shortcut: None, group: 2 },
    ToolInfo { tool: Tool::Prism, icon: icon::HEXAGON, key: "tool-prism", shortcut: None, group: 2 },
    ToolInfo { tool: Tool::Text, icon: icon::TEXT_T, key: "tool-text", shortcut: Some(Key::T), group: 3 },
];

pub fn tool_info(tool: Tool) -> &'static ToolInfo {
    TOOLS.iter().find(|t| t.tool == tool).unwrap_or(&TOOLS[0])
}

/// Values the next new shape is made with; edited in the tool options bar.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Params {
    pub size: [f64; 3],
    pub radius: f64,
    pub top_radius: f64,
    pub height: f64,
    pub sides: u32,
    pub segments: u32,
    /// 0 makes a solid part; anything else a shell with this wall.
    pub wall: f64,
    pub open_top: bool,
    /// Percent of the hollow filled with ribs.
    pub infill: f64,
    pub text: String,
    pub font: String,
    pub text_size: f64,
    pub text_height: f64,
    #[serde(default)]
    pub text_style: gp_kernel::text::TextStyle,
    pub radii: [f64; 3],
}

impl Default for Params {
    fn default() -> Self {
        Self {
            size: [40.0, 30.0, 20.0],
            radius: 15.0,
            top_radius: 5.0,
            height: 20.0,
            sides: 6,
            segments: 48,
            wall: 0.0,
            open_top: true,
            infill: 0.0,
            text: "Text".into(),
            font: String::new(),
            text_size: 16.0,
            text_height: 2.0,
            text_style: gp_kernel::text::TextStyle::default(),
            radii: [20.0, 14.0, 10.0],
        }
    }
}

impl Params {
    pub fn fill(&self) -> Fill {
        if self.wall > 0.0 {
            Fill::Shell { wall: self.wall, open_top: self.open_top, infill: self.infill / 100.0 }
        } else {
            Fill::Solid
        }
    }
}

/// A shape being drawn in the viewport.
#[derive(Clone, Debug, PartialEq)]
pub enum Draft {
    None,
    /// Dragging out a rectangle or circle on the work plane.
    Footprint { start: DVec3, cur: DVec3 },
    /// Setting the corners and curves of a path, an outline or a wall.
    Points { pts: Vec<gp_kernel::paths::Knot>, cur: DVec3 },
    /// The outline is done; moving the pointer sets the height.
    Pull {
        profile: Profile,
        origin: DVec3,
        height: f64,
        wall: f64,
        anchor: egui::Pos2,
        /// The user typed a value, so the pointer no longer changes it.
        height_locked: bool,
        /// The tool that drew it: a box, a cylinder, or a plain outline.
        kind: Tool,
    },
}

/// A move or turn handle being dragged in a view.
pub struct HandleDrag {
    /// 0, 1, 2 for X, Y, Z; for a cube see `stretch::cubes`.
    pub axis: usize,
    pub grip: crate::viewport::Grip,
    pub pivot: DVec3,
    /// Where along the axis (mm) or around it (radians) the drag began.
    pub start: f64,
    /// How far it has gone: mm, or degrees.
    pub value: f64,
    /// The parts that move: where each rested, and the motion that the
    /// joints above it give it.
    pub originals: Vec<(Id, Transform, DMat4)>,
    /// Joints of the parts that move: (joint, origin, axis, motion above).
    pub joints: Vec<(Id, [f64; 3], [f64; 3], DMat4)>,
    /// For a cube: what is stretched.
    pub stretch: Option<crate::stretch::Stretch>,
    /// The piece of a combined part that moves, and not the part.
    pub piece: Option<crate::pieces::Held>,
}

pub struct MoveDrag {
    pub start: DVec3,
    /// Where each part rested, and the motion the joints above it give it.
    pub originals: Vec<(Id, [f64; 3], DMat4)>,
    pub joint_origins: Vec<(Id, [f64; 3], DMat4)>,
    pub moved: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Good,
    Bad,
}

pub struct Toast {
    pub text: String,
    pub kind: ToastKind,
    pub until: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: String,
    pub language: String,
    pub grid_step: f64,
    pub snap: bool,
    pub show_grid: bool,
    pub show_edges: bool,
    /// Something of a known size drawn beside the parts.
    pub beside: crate::beside::Beside,
    /// The numbers of bins and pieces, written on them.
    pub show_numbers: bool,
    pub four_views: bool,
    /// How the views are arranged when more than one is shown.
    pub view_layout: ViewLayout,
    /// Views that have a window of their own.
    pub views_out: [bool; 4],
    /// Where the toolbars and panels are.
    pub dock: crate::dock::Layout,
    /// The printer, its nozzle and the slicer.
    pub print: crate::print::Settings,
    /// What plastic, electricity and bought parts cost.
    pub prices: gp_kernel::prices::Prices,
    /// What was exported last, and how.
    pub export: crate::exporting::Choice,
    pub float_parts: bool,
    pub float_properties: bool,
    pub float_motion: bool,
    pub show_right_panel: bool,
    /// Which lines the terminal shows.
    pub terminal: crate::terminal::Show,
    /// Let other programs ask this window to open a project.
    pub accept_files: bool,
    /// Let an assistant work in the project that is open.
    pub guests: bool,
    /// Save a project that has a file a few seconds after each change.
    pub autosave: bool,
    /// Keep the steps of each project for the next time it is opened.
    pub keep_steps: bool,
    /// Projects opened lately, newest first.
    pub recent: Vec<String>,
    /// Commands run lately from the command search, newest first.
    pub recent_commands: Vec<String>,
    /// Where the window was, to put it back there.
    pub window: Option<WindowState>,
    /// Named panel layouts, and which one is in use.
    pub workspaces: Vec<Workspace>,
    pub workspace: usize,
    /// Show designs of others with the picture from the page of their maker.
    pub design_pictures: bool,
    /// Ask GitHub for a newer version when the program starts.
    pub check_updates: bool,
    /// When that was asked last, in seconds, and a version not to offer again.
    pub updates_asked: u64,
    pub skip_version: String,
    /// Where Meshwright is, when it is not in a usual place.
    pub meshwright_exe: String,
    #[serde(default)]
    pub blender_exe: String,
    /// Move and turn handles on what is selected.
    pub show_handles: bool,
    /// Names under the toolbar's icons.
    pub tool_names: bool,
    /// Which mouse buttons turn and move the view.
    pub navigation: crate::settings::Navigation,
    /// Keys that were changed, by command. An empty text means no key.
    pub keys: std::collections::BTreeMap<String, String>,
    /// The size of the interface; 1 is as designed.
    pub zoom: f32,
    /// The start screen is shown for an empty project.
    pub start_screen: bool,
    /// Tools that have been used once: their first hint is not shown again.
    pub tools_learned: Vec<String>,
    /// Lessons that have been gone through to the end.
    pub lessons_done: Vec<String>,
    /// Which sections of Properties are open, and Motion shown always.
    pub panels: crate::panels::Saved,
    pub params: Params,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "geekatplay-dark".into(),
            language: String::new(),
            grid_step: 1.0,
            snap: true,
            show_grid: true,
            show_edges: true,
            beside: Default::default(),
            show_numbers: true,
            four_views: false,
            view_layout: ViewLayout::Four,
            views_out: [false; 4],
            dock: crate::dock::Layout::default(),
            print: Default::default(),
            prices: Default::default(),
            export: Default::default(),
            float_parts: false,
            float_properties: false,
            float_motion: false,
            show_right_panel: true,
            terminal: Default::default(),
            accept_files: true,
            guests: true,
            autosave: true,
            keep_steps: true,
            design_pictures: true,
            check_updates: true,
            updates_asked: 0,
            skip_version: String::new(),
            recent: Vec::new(),
            recent_commands: Vec::new(),
            window: None,
            workspaces: Vec::new(),
            workspace: 0,
            meshwright_exe: String::new(),
            blender_exe: String::new(),
            show_handles: true,
            tool_names: true,
            navigation: Default::default(),
            keys: Default::default(),
            zoom: 1.0,
            start_screen: true,
            tools_learned: Vec::new(),
            lessons_done: Vec::new(),
            panels: Default::default(),
            params: Params::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowState {
    pub pos: [f32; 2],
    pub size: [f32; 2],
    pub maximized: bool,
}

/// A named arrangement of the window: which panels show and how the views
/// are laid out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Workspace {
    pub name: String,
    pub four_views: bool,
    pub show_right_panel: bool,
    pub float_parts: bool,
    pub float_properties: bool,
    pub float_motion: bool,
    /// Where the toolbars and panels are. Older workspaces have none and
    /// are read from the three flags above.
    #[serde(default)]
    pub dock: Option<crate::dock::Layout>,
    #[serde(default)]
    pub view_layout: Option<ViewLayout>,
}

/// How several views share the middle of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ViewLayout {
    /// Two side by side.
    Two,
    /// Two, one above the other.
    TwoStacked,
    /// A large one and two small ones beside it.
    Three,
    Four,
}

impl ViewLayout {
    pub const ALL: [ViewLayout; 4] = [ViewLayout::Two, ViewLayout::TwoStacked, ViewLayout::Three, ViewLayout::Four];

    pub fn key(self) -> &'static str {
        match self {
            ViewLayout::Two => "view-layout-two",
            ViewLayout::TwoStacked => "view-layout-two-stacked",
            ViewLayout::Three => "view-layout-three",
            ViewLayout::Four => "view-layout-four",
        }
    }

    /// The views it shows, in the order of its cells.
    pub fn views(self) -> &'static [usize] {
        match self {
            ViewLayout::Two | ViewLayout::TwoStacked => &[1, 0],
            ViewLayout::Three => &[0, 1, 2],
            // Top-left is the plan, as on an engineering drawing; the free
            // view sits top-right.
            ViewLayout::Four => &[1, 0, 2, 3],
        }
    }
}

/// Whether the pointer works on whole parts or on the points, edges and
/// faces of one part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Object,
    Edit,
}

/// A rectangle or freehand loop being dragged out to select with.
pub struct SelectDrag {
    pub view: usize,
    pub points: Vec<egui::Pos2>,
    pub lasso: bool,
    /// Add to the selection instead of replacing it.
    pub add: bool,
}

/// One open project that is not the one on screen.
pub struct Tab {
    pub uid: u64,
    pub doc: Document,
    committed: Document,
    undo: Vec<Step>,
    redo: Vec<Step>,
    kept: Option<u128>,
    pub path: Option<PathBuf>,
    pub dirty: bool,
    selection: Vec<Id>,
    views: [Camera; 4],
    play_joint: Option<Id>,
    accepted: Vec<crate::print::Accepted>,
    exported_to: Option<(PathBuf, crate::exporting::Choice)>,
}

#[derive(Default, Serialize, Deserialize)]
struct Session {
    active: usize,
    tabs: Vec<SessionTab>,
}

#[derive(Serialize, Deserialize)]
struct SessionTab {
    uid: u64,
    path: Option<PathBuf>,
    dirty: bool,
}

pub fn load_settings() -> Settings {
    std::fs::read_to_string(data_dir().join("settings.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

#[derive(Clone, PartialEq)]
pub struct GearDialog {
    pub spec: GearSpec,
    pub mate_teeth: u32,
    pub pair: bool,
    /// How its teeth meet others; none when the play was typed.
    pub teeth_fit: Option<gp_kernel::fits::Fit>,
    /// How it sits on its shaft; none when the hole is as drawn.
    pub shaft_fit: Option<gp_kernel::fits::Fit>,
}

impl GearDialog {
    /// Whether a second gear can be meshed with this kind.
    pub fn can_pair(&self) -> bool {
        self.spec.takes_mate()
    }

    pub fn pairs(&self) -> bool {
        self.pair && self.can_pair()
    }

    /// The second gear. One that is cut for its mate knows its teeth.
    pub fn mate(&self) -> GearSpec {
        match self.spec.kind {
            GearKind::Bevel { mate_teeth } | GearKind::Crown { mate_teeth } => self.spec.mate(mate_teeth),
            _ => self.spec.mate(self.mate_teeth),
        }
    }
}

pub struct App {
    pub doc: Document,
    committed: Document,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// The file as it was when its steps were kept last.
    kept: Option<u128>,
    changes: u64,
    pub path: Option<PathBuf>,
    pub dirty: bool,
    /// Every open project in tab order; the one on screen is `None` here
    /// because its data lives in the fields above.
    pub tabs: Vec<Option<Tab>>,
    pub active_tab: usize,
    tab_uid: u64,
    next_uid: u64,

    pub scene: Scene,
    pub fonts: SystemFonts,
    pub skin: Skin,
    pub themes: Vec<gp_theme::Theme>,
    pub settings: Settings,
    saved_settings: Settings,
    pub data_dir: PathBuf,
    pub gpu_ok: bool,

    pub selection: Vec<Id>,
    pub hover: Option<Id>,
    pub tool: Tool,
    pub mode: Mode,
    /// The part being edited in edit mode.
    pub focus: Option<Id>,
    pub select_drag: Option<SelectDrag>,
    pub pie: Option<crate::pie::Pie>,
    pub flyout: Option<&'static str>,
    /// The tool each toolbar family showed last.
    pub family_last: std::collections::HashMap<&'static str, Tool>,
    pub draft: Draft,
    /// Keys pressed in a window of its own, for the main one, and whether
    /// something is being typed there.
    pub passed: (Vec<egui::Event>, bool),
    /// How the plane that is drawn on is turned: X and Y of the drawing lie
    /// in it, and Z is the way it is pulled. Plain on the plate.
    pub draft_turn: DQuat,
    /// The sizes typed while drawing.
    pub typing: crate::typing::Typing,
    pub drag: Option<MoveDrag>,
    pub handle_drag: Option<HandleDrag>,
    /// The parts an Alt-drag left behind while their copies are dragged.
    pub drag_copy: Option<Vec<Id>>,
    /// The copies that were made for it.
    drag_copies: Vec<Id>,
    /// The typed "make copies" values of the Properties panel.
    pub copy_offset: [f64; 3],
    pub copy_turn: [f64; 3],
    pub copy_count: u32,
    /// Copies in a row share their shape with the original.
    pub copy_linked: bool,
    /// The handle under the pointer: (axis, true for a turn ring).
    pub handle_hover: Option<(usize, crate::viewport::Grip)>,
    /// Alt-drag on empty space is turning the view.
    pub orbiting: bool,
    /// The press that is held made its view the active one: the handles
    /// that appear with that are not what was pressed on.
    pub view_woke: Option<usize>,
    /// Places the last check pointed at, ringed in the views.
    pub marks: Vec<DVec3>,
    /// What the checks before printing found.
    pub print: crate::print::State,
    /// The fits of the part in Properties.
    pub fits: crate::fit_fields::Cache,
    pub gears: crate::gear_match::Cache,
    /// The Export window, while it is open.
    pub export_form: Option<crate::exporting::Choice>,
    pub outline: crate::outline::State,
    pub pen: crate::pen::State,
    pub path_edit: crate::path_edit::State,
    pub pieces: crate::pieces::State,
    pub show_steps: bool,
    pub variables: crate::variables::State,
    /// Where this project was exported to, for doing it again.
    pub exported_to: Option<(PathBuf, crate::exporting::Choice)>,
    pub writing: Option<crate::exporting::Writing>,
    pub command: crate::command::State,
    /// The link being set up in the Motion panel: driver, driven, ratio.
    pub new_link: (Option<Id>, Option<Id>, f64),
    /// The start screen, the guided first part and the first hints.
    pub start: crate::start::State,
    pub tutor: crate::tutor::State,
    pub measure: Vec<DVec3>,
    pub cursor: Option<DVec3>,

    pub views: [Camera; 4],
    pub active_view: usize,
    /// Where each view was drawn last frame, for commands given by key.
    pub view_rects: [egui::Rect; 4],

    pub playing: bool,
    pub play_joint: Option<Id>,
    pub play_speed: f64,
    /// A worked-out run that is shown at its own speed.
    pub showing: Option<crate::running::Show>,
    pub check_clashes: bool,
    /// The parts pulled apart to be looked at, and lids that open.
    pub apart: crate::apart::State,

    pub toasts: Vec<Toast>,
    /// Everything that was said, see `terminal`.
    pub terminal: crate::terminal::State,
    /// The form that is open in the side panel.
    pub form: Option<crate::forms::Form>,
    pub stress: crate::strength::State,
    /// Which step of the work is at the top.
    pub flow: crate::flow::State,
    pub filaments: crate::filaments::State,
    pub plugs: crate::plugs::State,
    pub library: crate::library::State,
    pub edit: crate::edit::State,
    /// What the Parts and Properties panels keep between frames.
    pub panels: crate::panels::State,
    pub show_about: bool,
    /// The question about a newer version.
    pub updates: crate::update::Updates,
    pub licence: crate::licence::State,
    pub coffee: crate::coffee::State,
    pub show_shortcuts: bool,
    pub settings_form: crate::settings::State,
    /// Parts copied with Ctrl+C, kept across project tabs.
    pub clipboard: Vec<gp_kernel::scene::Part>,
    /// The groups the copied parts were listed under.
    pub clipboard_groups: Vec<gp_kernel::scene::PartGroup>,
    /// Slicers found on this computer, looked up once.
    pub slicers: Vec<crate::slicers::Slicer>,
    pub confirm_discard: Option<Unanswered>,
    /// Where the keys are, for working without a mouse.
    pub access: crate::access::State,
    inbox: Option<crate::link::Inbox>,
    /// A request that waits until the user has let go.
    held: Option<crate::link::Ask>,
    /// The assistant that works in a project, if one does.
    pub guest: Option<crate::together::Guest>,
    /// The plugins found in the plugins folder.
    pub plugins: Vec<crate::plugins::Plugin>,
    pub plugin_running: Option<crate::plugins::Running>,
    pub(crate) wake: egui::Context,
    last_autosave: f64,
    /// The title the window was given last.
    said_title: String,
    /// The project as it was last drawn, and until when it is drawn without a
    /// pause.
    seen_design: u64,
    awake_until: f64,
    autosave_due: bool,
    last_change: f64,
}

/// What to do once the user has agreed to lose unsaved changes.
#[derive(Clone, PartialEq)]
pub enum Pending {
    New,
    Open,
    CloseTab(usize),
    /// A file named by another program or the command line.
    OpenFile(PathBuf),
    Quit,
}

/// A project the question about unsaved changes is about.
#[derive(Clone)]
pub struct Unsaved {
    uid: u64,
    pub name: String,
    /// Ticked: save it. Unticked: its changes are given up.
    pub save: bool,
}

/// The question about unsaved changes, and what happens once it is answered.
#[derive(Clone)]
pub struct Unanswered {
    pub then: Pending,
    pub projects: Vec<Unsaved>,
}

/// What can be switched on or off for a part, or for all of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flag {
    Hidden,
    Locked,
    SeeThrough,
}

impl Flag {
    /// The field it is kept in. Hidden is the opposite of visible.
    fn of(self, part: &mut gp_kernel::scene::Part) -> &mut bool {
        match self {
            Flag::Hidden => &mut part.visible,
            Flag::Locked => &mut part.locked,
            Flag::SeeThrough => &mut part.see_through,
        }
    }
}

/// Open a file with the program the system uses for it.
pub fn open_with_system(path: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut c = std::process::Command::new("explorer");
        c.arg(path);
        c
    };
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut c = std::process::Command::new("open");
        c.arg(path);
        c
    };
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let mut command = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(path);
        c
    };
    command.spawn().map(|_| ())
}

/// Open a page in the browser. Only web addresses are taken, so that no text
/// can start a program.
pub fn open_page(address: &str) -> std::io::Result<()> {
    if !address.starts_with("https://") || address.contains(char::is_whitespace) {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    #[cfg(target_os = "windows")]
    return std::process::Command::new("rundll32").arg("url.dll,FileProtocolHandler").arg(address).spawn().map(|_| ());
    #[cfg(not(target_os = "windows"))]
    open_with_system(Path::new(address))
}

pub fn data_dir() -> PathBuf {
    // For tests and portable installs: keep everything in one given folder.
    if let Some(home) = std::env::var_os("MECHWRIGHT_HOME") {
        return PathBuf::from(home);
    }
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    };
    base.unwrap_or_else(std::env::temp_dir).join("Geekatplay").join("Mechwright")
}

fn default_workspaces() -> Vec<Workspace> {
    let w = |key: &str, four_views| Workspace {
        name: tr(key),
        four_views,
        show_right_panel: true,
        float_parts: false,
        float_properties: false,
        float_motion: false,
        dock: None,
        view_layout: None,
    };
    vec![w(WORKSPACES[0], false), w(WORKSPACES[1], true)]
}

/// The layouts that come with the app. One the user has renamed is theirs.
const WORKSPACES: [&str; 2] = ["workspace-design", "workspace-drafting"];
/// A layout from before there were steps: testing is one now.
const OLD_WORKSPACE: &str = "workspace-assembly";

/// Name them in the language in use, whichever they were named in.
fn name_workspaces(list: &mut [Workspace]) {
    let is = |w: &Workspace, key: &str| i18n::LANGUAGES.iter().any(|l| i18n::tr_in(l.0, key) == w.name);
    for w in list {
        if let Some(key) = WORKSPACES.iter().find(|k| is(w, k)) {
            w.name = tr(key);
        }
    }
}

fn recovery_path(dir: &Path) -> PathBuf {
    dir.join(format!("recovery.{FILE_EXT}"))
}

/// Same document apart from where the joints currently stand, so that
/// playing a motion does not flood the undo history. Springs and cups that
/// bend with it are the same too.
pub(crate) fn same_design(a: &Document, b: &Document) -> bool {
    a.parts.len() == b.parts.len()
        && a.parts.iter().zip(&b.parts).all(|(x, y)| x.same_made(y))
        && a.groups == b.groups
        && a.variables == b.variables
        && a.variants == b.variants
        && a.recipes == b.recipes
        && a.springs == b.springs
        && a.links == b.links
        && a.joints.len() == b.joints.len()
        && a.joints.iter().zip(&b.joints).all(|(x, y)| {
            let mut y = y.clone();
            y.value = x.value;
            *x == y
        })
}

/// The size of a file as people say it.
pub fn size_of_file(bytes: u64) -> String {
    if bytes < 1_000_000 { format!("{} kB", bytes.div_ceil(1000)) } else { format!("{:.1} MB", bytes as f64 / 1e6) }
}

/// Sizes along the axes of a drawing, as sizes along X, Y and Z.
fn across(turn: DQuat, sizes: [f64; 3]) -> [f64; 3] {
    let sum = (0..3).fold(DVec3::ZERO, |sum, i| sum + (turn * DVec3::AXES[i]).abs() * sizes[i]);
    sum.to_array().map(|v| (v * 1e6).round() / 1e6)
}

impl App {
    /// The app with its settings and the projects of the last session, but
    /// without what the command line asks for. Needs no window, so tests can
    /// use it.
    pub(crate) fn build(ctx: &egui::Context, gpu_ok: bool, data_dir: PathBuf, mut settings: Settings) -> Self {
        let _ = std::fs::create_dir_all(&data_dir);
        if settings.language.is_empty() {
            settings.language = i18n::system_language().into();
        }
        i18n::set_language(&settings.language);
        // A settings file may hold anything, and the plate is drawn from this.
        for v in &mut settings.print.size {
            *v = if v.is_finite() { v.clamp(20.0, 2000.0) } else { 256.0 };
        }
        let (themes, _) = gp_theme::load_all(&data_dir.join("skins"));
        let theme = themes.iter().find(|t| t.id == settings.theme).or(themes.first());
        // A theme that is gone or cannot be read: the settings name the one
        // in use, so that the list of themes marks what is seen.
        if let Some(t) = theme {
            if settings.theme != t.id {
                settings.theme.clone_from(&t.id);
            }
        }
        let skin = theme.map_or_else(
            || {
                Skin::new(&gp_theme::Theme {
                    id: String::new(),
                    name: String::new(),
                    author: String::new(),
                    dark: true,
                    colors: gp_theme::Colors::default(),
                    shape: gp_theme::Shape::default(),
                })
            },
            Skin::new,
        );
        crate::fonts::install(ctx);
        skin.apply(ctx, true);
        let fonts = SystemFonts::scan();
        if settings.params.font.is_empty() || !fonts.names().any(|n| n == settings.params.font) {
            settings.params.font = fonts.default_name();
        }
        let mut app = Self {
            doc: Document::default(),
            committed: Document::default(),
            undo: Vec::new(),
            redo: Vec::new(),
            kept: None,
            path: None,
            dirty: false,
            tabs: vec![None],
            active_tab: 0,
            tab_uid: 1,
            next_uid: 2,
            scene: Scene::default(),
            fonts,
            skin,
            themes,
            saved_settings: settings.clone(),
            settings,
            gpu_ok,
            selection: Vec::new(),
            hover: None,
            tool: Tool::Select,
            mode: Mode::Object,
            focus: None,
            select_drag: None,
            pie: None,
            flyout: None,
            family_last: std::collections::HashMap::new(),
            draft: Draft::None,
            passed: (Vec::new(), false),
            draft_turn: DQuat::IDENTITY,
            typing: crate::typing::Typing::default(),
            drag: None,
            handle_drag: None,
            drag_copy: None,
            drag_copies: Vec::new(),
            copy_offset: [20.0, 0.0, 0.0],
            copy_turn: [0.0; 3],
            copy_count: 1,
            copy_linked: false,
            handle_hover: None,
            orbiting: false,
            view_woke: None,
            changes: 0,
            marks: Vec::new(),
            fits: Default::default(),
            gears: Default::default(),
            print: Default::default(),
            export_form: None,
            outline: crate::outline::State::default(),
            pen: crate::pen::State::default(),
            path_edit: crate::path_edit::State::default(),
            pieces: crate::pieces::State::default(),
            show_steps: false,
            variables: crate::variables::State::default(),
            exported_to: None,
            writing: None,
            command: Default::default(),
            new_link: (None, None, 1.0),
            start: Default::default(),
            tutor: Default::default(),
            measure: Vec::new(),
            cursor: None,
            views: [
                Camera::new(ViewKind::Perspective),
                Camera::new(ViewKind::Top),
                Camera::new(ViewKind::Front),
                Camera::new(ViewKind::Right),
            ],
            active_view: 0,
            view_rects: [egui::Rect::ZERO; 4],
            playing: false,
            play_joint: None,
            play_speed: 60.0,
            showing: None,
            check_clashes: true,
            apart: Default::default(),
            toasts: Vec::new(),
            terminal: Default::default(),
            form: None,
            stress: Default::default(),
            flow: Default::default(),
            filaments: Default::default(),
            plugs: crate::plugs::State::default(),
            library: Default::default(),
            edit: Default::default(),
            panels: Default::default(),
            show_about: false,
            updates: Default::default(),
            licence: Default::default(),
            coffee: Default::default(),
            show_shortcuts: false,
            settings_form: Default::default(),
            clipboard: Vec::new(),
            clipboard_groups: Vec::new(),
            slicers: crate::slicers::installed(),
            confirm_discard: None,
            access: Default::default(),
            inbox: None,
            held: None,
            guest: None,
            plugins: crate::plugins::scan(&crate::plugins::dir()),
            plugin_running: None,
            wake: ctx.clone(),
            last_autosave: 0.0,
            said_title: String::new(),
            seen_design: 0,
            awake_until: 0.0,
            autosave_due: false,
            last_change: 0.0,
            data_dir,
        };
        if app.settings.workspaces.is_empty() {
            app.settings.workspaces = default_workspaces();
        }
        // Testing is a step at the top now, not a layout.
        let old = app.settings.workspaces.iter().position(|w| i18n::LANGUAGES.iter().any(|l| i18n::tr_in(l.0, OLD_WORKSPACE) == w.name));
        if let Some(old) = old.filter(|_| app.settings.workspaces.len() > 1) {
            app.settings.workspaces.remove(old);
            if app.settings.workspace >= old {
                app.settings.workspace = app.settings.workspace.saturating_sub(1);
            }
        }
        name_workspaces(&mut app.settings.workspaces);
        if (0.5..=3.0).contains(&app.settings.zoom) {
            ctx.set_zoom_factor(app.settings.zoom);
        }
        // Settings from before the panels could be moved about.
        let s = &mut app.settings;
        if s.float_parts || s.float_properties || s.float_motion {
            s.dock = crate::dock::Layout::from_floats(s.float_parts, s.float_properties, s.float_motion);
            (s.float_parts, s.float_properties, s.float_motion) = (false, false, false);
        }
        app.restore_session();
        app
    }

    pub fn new(cc: &eframe::CreationContext<'_>, open: Option<PathBuf>) -> Self {
        let mut app = Self::build(&cc.egui_ctx, crate::render::install(cc), data_dir(), load_settings());
        gp_kernel::materials::set_measured(&app.settings.print.measured);
        let graphics = cc.wgpu_render_state.as_ref().map(|s| s.adapter.get_info()).map(|i| format!("{}, {:?} {}", i.name, i.backend, i.driver_info));
        crate::terminal::hello(&mut app, graphics);
        if let Some(path) = open {
            if path.extension().is_some_and(|e| e.eq_ignore_ascii_case(FILE_EXT)) {
                app.load(&path);
            } else {
                // A mesh, script or board given at start goes into the open project.
                app.open_any(path, &cc.egui_ctx);
            }
        }
        // For checking the interface by eye without touching the mouse:
        // MECHWRIGHT_SHOW=select,search,walls,form:add_cam
        for what in std::env::var("MECHWRIGHT_SHOW").unwrap_or_default().split(',') {
            match what.trim() {
                "select" => {
                    app.selection = app.doc.parts.iter().take(1).map(|p| p.id).collect();
                }
                "search" => crate::command::toggle(&mut app),
                "print" => crate::print::open(&mut app),
                "export" => crate::exporting::open(&mut app),
                "four" => app.settings.four_views = true,
                // Nothing of the first start shows by itself; "start" and
                // "guide" call the start screen and the guided part.
                "notour" => app.start.quiet = true,
                "coffee" => crate::coffee::pretend(&mut app, "card"),
                "cup" => crate::coffee::pretend(&mut app, "cup"),
                "start" => crate::start::call(&mut app),
                "guide" => crate::start::begin_guide(&mut app),
                other => {
                    // dock:tools=top  dock:parts=window  layout:three  viewout:2
                    if let Some((name, place)) = other.strip_prefix("dock:").and_then(|d| d.split_once('=')) {
                        use crate::dock::{Module, Place};
                        let module = match name {
                            "tools" => Module::Tools,
                            "options" => Module::Options,
                            "parts" => Module::Parts,
                            "properties" => Module::Properties,
                            "print" => Module::Print,
                            "form" => Module::Form,
                            "terminal" => Module::Terminal,
                            _ => Module::Motion,
                        };
                        let place = match place {
                            "left" => Place::Left,
                            "right" => Place::Right,
                            "top" => Place::Top,
                            "bottom" => Place::Bottom,
                            "float" => Place::Float,
                            "window" => Place::Window,
                            _ => Place::Hidden,
                        };
                        app.settings.dock.put(module, place);
                    }
                    if let Some(layout) = other.strip_prefix("layout:") {
                        app.settings.four_views = true;
                        app.settings.view_layout = match layout {
                            "two" => ViewLayout::Two,
                            "stacked" => ViewLayout::TwoStacked,
                            "three" => ViewLayout::Three,
                            _ => ViewLayout::Four,
                        };
                    }
                    if let Some(index) = other.strip_prefix("viewout:").and_then(|n| n.parse::<usize>().ok()).filter(|n| *n < 4) {
                        app.settings.views_out[index] = true;
                    }
                    // library:add-cam  settings:keys
                    if let Some(thing) = other.strip_prefix("library:").and_then(|k| crate::library::THINGS.iter().find(|t| t.key == k)) {
                        crate::library::open(&mut app, thing.key);
                    }
                    if let Some(key) = other.strip_prefix("open:").and_then(crate::forms::known) {
                        crate::forms::open(&mut app, key);
                    }
                    if let Some(page) = other.strip_prefix("settings:") {
                        crate::settings::open_at(&mut app, page);
                    }
                    if let Some(tool) = other.strip_prefix("form:") {
                        crate::command::open_form(&mut app, tool, &serde_json::json!({}));
                    }
                }
            }
        }
        app
    }

    /// Say something: in the terminal, and in a message over the views
    /// while the terminal is not in sight.
    pub fn toast(&mut self, text: impl Into<String>, kind: ToastKind) {
        let text = crate::messages::said(&text.into());
        self.log(kind.into(), "log-window", text.as_str());
        // `until` is filled in when first shown, where the clock is known.
        self.toasts.push(Toast { text, kind, until: 0.0 });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    pub fn fail(&mut self, e: impl std::fmt::Display) {
        self.toast(e.to_string(), ToastKind::Bad);
    }

    pub fn title(&self) -> String {
        let name = self
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map_or_else(|| tr("untitled"), |n| n.to_string_lossy().into_owned());
        format!("{}{} — {}", name, if self.dirty { " •" } else { "" }, tr("app-name"))
    }

    pub fn set_theme(&mut self, ctx: &egui::Context, id: &str) {
        if let Some(theme) = self.themes.iter().find(|t| t.id == id) {
            self.skin = Skin::new(theme);
            self.skin.apply(ctx, true);
            self.settings.theme = id.to_owned();
        }
    }

    pub fn set_language(&mut self, code: &str) {
        i18n::set_language(code);
        self.settings.language = code.to_owned();
        name_workspaces(&mut self.settings.workspaces);
    }

    pub fn set_tool(&mut self, tool: Tool) {
        self.tool = tool;
        self.select_drag = None;
        self.draft = Draft::None;
        if let Some(drag) = self.drag.take() {
            self.settle_copy(drag.moved);
        }
        self.measure.clear();
    }

    // ---- history -------------------------------------------------------

    /// Called once per frame: when an edit has settled, record it for undo
    /// and save a recovery copy.
    pub fn end_frame(&mut self, ctx: &egui::Context) {
        crate::filaments::settle(self, ctx);
        let busy = ctx.input(|i| i.pointer.any_down()) || self.drag.is_some() || self.handle_drag.is_some();
        // A group whose last part went goes with it, as part of the same step.
        self.doc.tidy_groups();
        if !busy && !same_design(&self.doc, &self.committed) {
            crate::messages::name_new(&mut self.doc, &self.committed);
            crate::variables::settle(self);
            crate::follows::go_along(self);
            let said = crate::changes::between(&self.committed, &self.doc, &|id| self.scene.built(id).map(|b| b.report.size));
            let next = self.doc.clone();
            self.record(next, said);
            self.changes += 1;
            self.dirty = true;
            self.autosave_due = true;
            self.last_change = ctx.input(|i| i.time);
        }
        let now = ctx.input(|i| i.time);
        if self.autosave_due {
            let rest = self.last_autosave + 2.0 - now;
            if rest < 0.0 {
                self.autosave_due = false;
                self.last_autosave = now;
                self.write_session();
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(rest + 0.01));
            }
        }
        // A project that has a file is saved to it once the work has rested.
        if self.settings.autosave && self.dirty && !busy && now - self.last_change > 5.0 {
            if let Some(path) = self.path.clone() {
                let text = licence::project_text(&self.doc);
                match text.and_then(|j| licence::write(&path, j.as_bytes()).map(|()| j)) {
                    Ok(text) => {
                        self.keep_steps(self.active_tab, &text, true);
                        self.dirty = false;
                        self.write_session();
                        self.log(Level::Detail, "log-files", trf("log-autosaved", &[&path.display()]));
                    }
                    Err(e) => {
                        // Do not retry every frame; the next change tries
                        // again. Said once, or the work seems saved.
                        self.last_change = f64::INFINITY;
                        self.fail(trf("toast-save-failed", &[&e]));
                    }
                }
            }
        }
        if self.dirty && self.settings.autosave && self.path.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }
        // Remember where the window is.
        let window = ctx.input(|i| {
            let v = i.viewport();
            let maximized = v.maximized.unwrap_or(false);
            match (v.outer_rect, v.inner_rect) {
                (Some(outer), Some(inner)) if !v.minimized.unwrap_or(false) => Some(WindowState { pos: outer.min.into(), size: inner.size().into(), maximized }),
                _ => None,
            }
        });
        if let Some(w) = window {
            // While maximised keep the earlier size, to restore to.
            match (&mut self.settings.window, w.maximized) {
                (Some(old), true) => old.maximized = true,
                (slot, _) => *slot = Some(w),
            }
        }
        let own = crate::tutor::own_settings(self);
        let settings = own.as_ref().unwrap_or(&self.settings);
        if *settings != self.saved_settings {
            self.saved_settings = settings.clone();
            if let Ok(json) = serde_json::to_string_pretty(&self.saved_settings) {
                let _ = export::write_atomic(&self.data_dir.join("settings.json"), json.as_bytes());
            }
        }
        self.let_go_of_locked();
        // A word to the window draws it again, so only say what is new.
        let title = self.title();
        if title != self.said_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.said_title = title;
        }
        self.stay_awake(ctx);
    }

    /// The window is drawn while something happens and a moment longer, so
    /// that everything comes to rest: what one frame changes, the next one
    /// may have to answer. After that once a second is enough for what
    /// nobody announced, and the computer can rest too.
    fn stay_awake(&mut self, ctx: &egui::Context) {
        let design = self.scene.doc_key();
        let (now, busy) = ctx.input(|i| (i.time, !i.events.is_empty() || i.pointer.any_down()));
        if busy || design != self.seen_design {
            self.seen_design = design;
            self.awake_until = now + AWAKE;
        }
        if now < self.awake_until {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }
    }

    /// Save the recovery copy now: time stands still while the window is
    /// out of sight, and so nothing that waits for it comes about.
    pub fn keep_safe(&mut self) {
        if std::mem::take(&mut self.autosave_due) {
            self.write_session();
        }
    }

    #[cfg(test)]
    pub fn undo_steps(&self) -> usize {
        self.undo.len()
    }

    /// The project as it was after the last finished edit.
    pub fn committed(&self) -> &Document {
        &self.committed
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// One more step that can be undone, and a line about it in the terminal.
    fn record(&mut self, next: Document, said: Vec<String>) {
        let words = if said.is_empty() { tr("steps-other") } else { said.join("\n") };
        for line in said {
            self.log(Level::Info, "log-design", line);
        }
        self.undo.push(Step::of(std::mem::replace(&mut self.committed, next), words));
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn undo(&mut self) {
        if let Some(at) = self.undo.len().checked_sub(1) {
            if let Some(to) = self.undo[at].past.doc().cloned() {
                self.stepped("edit-undo", &to);
            }
            self.go_to_step(at);
        }
    }

    /// What was done, in order, and how many of these steps stand.
    pub fn steps(&self) -> (Vec<String>, usize) {
        (self.undo.iter().chain(self.redo.iter().rev()).map(|s| s.said.clone()).collect(), self.undo.len())
    }

    /// The project as it was when so many steps stood.
    pub fn go_to_step(&mut self, at: usize) {
        let (before, all) = (self.undo.len(), self.undo.len() + self.redo.len());
        let at = at.min(all);
        if at == before {
            return;
        }
        self.marks.clear();
        // The project before each step and after the last one, in order.
        let (past, mut said): (Vec<_>, Vec<_>) = self.undo.iter().cloned().map(|s| (s.past, s.said)).unzip();
        let (later, then): (Vec<_>, Vec<_>) = self.redo.iter().rev().cloned().map(|s| (s.past, s.said)).unzip();
        let states: Vec<_> = past.into_iter().chain([Past::of(self.committed.clone())]).chain(later).collect();
        said.extend(then);
        let Some(doc) = states[at].doc().cloned() else {
            self.fail(tr("steps-lost"));
            return;
        };
        let step = |past: &std::sync::Arc<Past>, said: &String| Step { past: past.clone(), said: said.clone() };
        self.undo = states[..at].iter().zip(&said).map(|(p, s)| step(p, s)).collect();
        self.redo = states[at + 1..].iter().zip(&said[at..]).rev().map(|(p, s)| step(p, s)).collect();
        self.committed = doc;
        if self.undo.len() != before {
            self.doc = self.committed.clone();
            self.dirty = true;
            self.autosave_due = true;
            self.last_change = self.wake.input(|i| i.time);
        }
    }

    /// Take back one step alone. That is a new step itself.
    pub fn take_back(&mut self, at: usize) -> Result<(), gp_kernel::history::Why> {
        let Some(step) = self.undo.get(at) else { return Ok(()) };
        let after = self.undo.get(at + 1).map_or(Some(&self.committed), |s| s.past.doc());
        let (Some(before), Some(after)) = (step.past.doc(), after) else {
            self.fail(tr("steps-lost"));
            return Ok(());
        };
        self.doc = gp_kernel::history::without(before, after, &self.committed, &self.fonts)?;
        self.marks.clear();
        Ok(())
    }

    /// Say what a step back or forward does.
    fn stepped(&mut self, key: &str, to: &Document) {
        let said = crate::changes::between(&self.committed, to, &|_| None);
        let what = if said.is_empty() { tr(key) } else { format!("{}: {}", tr(key), said.join("\n")) };
        self.log(Level::Info, "log-design", what);
    }

    /// The project as somebody else has changed it, as one step to undo. What
    /// follows a changed part has been moved along already.
    pub fn take_change(&mut self, doc: Document) {
        self.marks.clear();
        let said = crate::changes::between(&self.committed, &doc, &|_| None);
        if !same_design(&self.committed, &doc) || self.committed.plates != doc.plates {
            self.record(doc.clone(), said);
            self.changes += 1;
            self.dirty = true;
            self.autosave_due = true;
            self.last_change = self.wake.input(|i| i.time);
        }
        self.doc = doc;
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.redo.last() {
            if let Some(to) = next.past.doc().cloned() {
                self.stepped("edit-redo", &to);
            }
            self.go_to_step(self.undo.len() + 1);
        }
    }

    // ---- files ---------------------------------------------------------

    fn reset(&mut self, doc: Document, path: Option<PathBuf>) {
        self.showing = None;
        self.apart = Default::default();
        self.marks.clear();
        self.panels.stop_typing();
        crate::strength::forget(self);
        self.doc = doc.clone();
        self.committed = doc;
        self.undo.clear();
        self.redo.clear();
        self.kept = None;
        self.path = path;
        self.dirty = false;
        self.selection.clear();
        // A form is about the parts of the project it was opened in.
        self.form = None;
        self.draft = Draft::None;
        self.playing = false;
        self.mode = Mode::Object;
        self.focus = None;
        self.autosave_due = true;
        // What belonged to the project that was here: its exports, what was
        // accepted for printing, the joint that played.
        self.exported_to = None;
        self.print.accepted.clear();
        self.print.forget();
        self.play_joint = None;
        self.drop_drags();
    }

    /// Nothing is held by the mouse any more. Part numbers start at 1 in
    /// every project, so a drag carried into another project would move the
    /// parts there that have the same numbers.
    fn drop_drags(&mut self) {
        self.drag = None;
        self.handle_drag = None;
        self.drag_copy = None;
        crate::pieces::drop_drag(self);
        self.select_drag = None;
        self.handle_hover = None;
        self.hover = None;
        self.orbiting = false;
        self.measure.clear();
    }

    /// Run `action` now, or ask first when there are unsaved changes.
    pub fn guarded(&mut self, action: Pending, ctx: &egui::Context) {
        // New and opened projects get their own tab, so only closing can lose work.
        let risky = match &action {
            Pending::CloseTab(i) => self.tab_dirty(*i),
            Pending::Quit => self.any_dirty(),
            _ => false,
        };
        if risky {
            self.ask_unsaved(action);
        } else {
            self.run_pending(action, ctx);
        }
    }

    /// Ask about every project the action would lose changes of. Ticks from
    /// a question that is already open are kept.
    fn ask_unsaved(&mut self, then: Pending) {
        let before = self.confirm_discard.take().map(|q| q.projects).unwrap_or_default();
        let projects = (0..self.tabs.len())
            .filter(|i| self.tab_dirty(*i) && !matches!(then, Pending::CloseTab(only) if only != *i))
            .map(|i| {
                let uid = self.tab_uid_at(i);
                // Two projects without a file have the same name: say what is in them.
                let name = match self.tab_path(i) {
                    Some(_) => self.tab_title(i),
                    None => trf("discard-untitled", &[&self.tab_title(i), &self.tab_doc(i).parts.len()]),
                };
                Unsaved { uid, name, save: before.iter().find(|b| b.uid == uid).is_none_or(|b| b.save) }
            })
            .collect();
        self.confirm_discard = Some(Unanswered { then, projects });
    }

    /// Carry out the answer: with `save`, write every ticked project first.
    /// Nothing is given up, closed or quit unless all of those were written;
    /// otherwise the question stays, with what is left. `pick` finds a file
    /// for a project that has none.
    pub fn answer_unsaved(&mut self, save: bool, ctx: &egui::Context, pick: impl Fn(&App, usize) -> Option<PathBuf>) {
        let Some(question) = self.confirm_discard.clone() else { return };
        let wanted = |p: &Unsaved| save && p.save;
        for project in question.projects.iter().filter(|p| wanted(p)) {
            let Some(i) = self.tab_index(project.uid).filter(|i| self.tab_dirty(*i)) else { continue };
            let path = self.tab_path(i).map(Path::to_path_buf).or_else(|| pick(self, i));
            if !path.is_some_and(|path| self.save_tab(i, path)) {
                self.ask_unsaved(question.then);
                return;
            }
        }
        for project in question.projects.iter().filter(|p| !wanted(p)) {
            if let Some(i) = self.tab_index(project.uid) {
                self.set_dirty(i, false);
                // Given up: its copy must not come back as recovered work.
                saving::remove(self.session_file(project.uid));
            }
        }
        self.confirm_discard = None;
        // Asks again if something else has changed in the meantime.
        self.guarded(question.then, ctx);
    }

    pub fn run_pending(&mut self, action: Pending, ctx: &egui::Context) {
        match action {
            Pending::New => self.new_tab(Document::default(), None),
            Pending::CloseTab(i) => self.close_tab(i),
            Pending::Open => {
                let picked = rfd::FileDialog::new().add_filter(tr("file-filter"), &[FILE_EXT]).pick_file();
                if let Some(path) = picked {
                    self.load(&path);
                }
            }
            Pending::OpenFile(path) => self.load(&path),
            Pending::Quit => {
                // Every project is saved or given up by now; those with a
                // file reopen next time.
                self.write_session();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    pub fn load(&mut self, path: &Path) {
        crate::coffee::walk(self);
        let loaded = std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|s| Document::from_json(&s).map(|d| (d, s)).map_err(|e| e.to_string()));
        match loaded {
            Ok((doc, text)) => {
                // Already open: go to it.
                if let Some(i) = (0..self.tabs.len()).find(|i| self.tab_path(*i).is_some_and(|p| p == path)) {
                    self.switch_tab(i);
                    return;
                }
                let pristine = self.path.is_none() && !self.dirty && self.doc.parts.is_empty();
                if pristine {
                    self.reset(doc, Some(path.to_owned()));
                } else {
                    self.new_tab(doc, Some(path.to_owned()));
                }
                (self.undo, self.redo, self.kept) = self.steps_of(&text);
                self.note_recent(path);
                self.zoom_fit();
                let d = &self.doc;
                let text = trf("log-opened", &[&path.display(), &d.parts.len(), &d.joints.len()]);
                self.log(Level::Info, "log-files", text);
            }
            Err(e) => self.fail(trf("toast-open-failed", &[&e])),
        }
    }

    fn steps_folder(&self) -> PathBuf {
        self.data_dir.join("steps")
    }

    /// The steps that were kept for a project file with this text.
    fn steps_of(&self, text: &str) -> (Vec<Step>, Vec<Step>, Option<u128>) {
        if !self.settings.keep_steps {
            return Default::default();
        }
        let number = past::number(text);
        past::read(&self.steps_folder(), number).map_or_else(Default::default, |(undo, redo)| (undo, redo, Some(number)))
    }

    /// Keep the steps of a project whose file was just written with this
    /// text. `same` says that it is the file it had before.
    fn keep_steps(&mut self, index: usize, text: &str, same: bool) {
        if !self.settings.keep_steps {
            return;
        }
        let (folder, number) = (self.steps_folder(), past::number(text));
        let (undo, redo, kept) = match &mut self.tabs[index] {
            Some(t) => (&t.undo, &t.redo, &mut t.kept),
            None => (&self.undo, &self.redo, &mut self.kept),
        };
        let before = kept.replace(number).filter(|_| same);
        past::keep(folder, number, before, undo.clone(), redo.clone());
    }

    /// Keep steps from now on, or not, and then delete what was kept.
    pub fn set_keep_steps(&mut self, on: bool) {
        self.settings.keep_steps = on;
        if !on {
            past::forget(&self.steps_folder());
        }
    }

    pub fn save(&mut self, save_as: bool) -> bool {
        let path = match (&self.path, save_as) {
            (Some(p), false) => Some(p.clone()),
            _ => self.pick_save_path(self.active_tab),
        };
        path.is_some_and(|path| self.save_tab(self.active_tab, path))
    }

    /// Ask where to save a project, starting from its own name and folder.
    pub fn pick_save_path(&self, index: usize) -> Option<PathBuf> {
        let stem = self.tab_title(index);
        let mut dialog = rfd::FileDialog::new().set_title(trf("save-which", &[&stem])).add_filter(tr("file-filter"), &[FILE_EXT]).set_file_name(format!("{stem}.{FILE_EXT}"));
        if let Some(folder) = self.tab_path(index).and_then(Path::parent).filter(|d| d.is_dir()) {
            dialog = dialog.set_directory(folder);
        }
        dialog.save_file()
    }

    /// Write one project, in front or not, to `path`.
    pub(crate) fn save_tab(&mut self, index: usize, path: PathBuf) -> bool {
        match licence::project_text(self.tab_doc(index)).and_then(|j| licence::write(&path, j.as_bytes()).map(|()| j)) {
            Ok(text) => {
                self.keep_steps(index, &text, self.tab_path(index) == Some(path.as_path()));
                self.note_recent(&path);
                let bytes = std::fs::metadata(&path).map_or(0, |m| m.len());
                self.log(Level::Info, "log-files", trf("log-saved", &[&path.display(), &size_of_file(bytes)]));
                match &mut self.tabs[index] {
                    Some(tab) => tab.path = Some(path),
                    None => self.path = Some(path),
                }
                self.set_dirty(index, false);
                self.write_session();
                self.toast(tr("toast-saved"), ToastKind::Good);
                true
            }
            Err(e) => {
                self.fail(trf("toast-save-failed", &[&e]));
                false
            }
        }
    }

    /// The name files of this project start with.
    pub fn stem(&self) -> String {
        self.path.as_ref().and_then(|p| p.file_stem()).map_or_else(|| tr("untitled"), |s| s.to_string_lossy().into_owned())
    }

    /// The parts named, or everything that is printed, as meshes in world
    /// space, and the names of parts that are not printable.
    fn export_meshes(&self, only: Option<Vec<Id>>) -> (Vec<(String, TriMesh)>, Vec<export::Finish>, Vec<String>) {
        let ids: Vec<Id> = only.unwrap_or_else(|| self.doc.parts.iter().filter(|p| crate::print::is_printed(p)).map(|p| p.id).collect());
        let mut meshes: Vec<(String, TriMesh)> = Vec::new();
        let mut colors = Vec::new();
        let mut broken = Vec::new();
        for id in ids {
            let (Some(part), Some(built)) = (self.doc.part(id), self.scene.built(id)) else { continue };
            if part.shape.is_line() {
                continue;
            }
            let Ok(solid) = built.solid() else {
                broken.push(part.name.clone());
                continue;
            };
            // A spring that a joint bends is printed as it is when free.
            let free = part.at_rest();
            let free = matches!(free, std::borrow::Cow::Owned(_)).then(|| free.solid(&self.fonts).ok()).flatten();
            let mesh = free.as_ref().unwrap_or(solid).transformed(&self.doc.pose(part)).print_mesh();
            if !mesh.report().is_printable() {
                broken.push(part.name.clone());
            }
            colors.push(part.finish_on(&mesh, &self.doc.pose(part)));
            meshes.push((part.name.clone(), mesh));
        }
        (meshes, colors, broken)
    }

    /// The parts chosen, or nothing chosen, which means all.
    fn chosen(&self) -> Option<Vec<Id>> {
        (!self.selection.is_empty()).then(|| self.selection.clone())
    }

    /// What an export has to offer: the meshes with their colours, and the
    /// parts that are not printable. None, and a word about it, without any.
    pub fn export_ready(&mut self, only: Option<Vec<Id>>) -> Option<(Vec<(String, TriMesh)>, Vec<export::Finish>, Vec<String>)> {
        let ready = self.export_meshes(only);
        if ready.0.is_empty() {
            self.toast(tr("toast-nothing-to-export"), ToastKind::Info);
            return None;
        }
        Some(ready)
    }

    /// Run one command of the API on the project. What it changes is one
    /// undo step; a failure is shown and changes nothing.
    fn api(&mut self, tool: &str, args: serde_json::Value) -> Option<serde_json::Value> {
        let fonts = SystemFonts::scan();
        let names = fonts.names().map(str::to_owned).collect();
        let mut session = gp_kernel::api::Session::new(Box::new(fonts), names);
        session.doc = self.doc.clone();
        session.printer = self.settings.print.conditions();
        let began = std::time::Instant::now();
        let done = session.call(tool, &args);
        self.log(Level::Detail, "log-command", format!("{tool} {args}  ({} ms)", began.elapsed().as_millis()));
        match done {
            Ok(done) => {
                self.doc = session.doc;
                Some(done)
            }
            Err(e) => {
                self.fail(e);
                None
            }
        }
    }

    /// Ids of the parts a command of the API reported adding.
    fn added(done: &serde_json::Value) -> Vec<Id> {
        done["parts"].as_array().into_iter().flatten().filter_map(|p| p["id"].as_u64()).collect()
    }

    /// Open whatever was dropped on the window: projects in tabs, meshes
    /// and board outlines into the open project, build scripts run.
    pub fn take_dropped(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input_mut(|i| std::mem::take(&mut i.raw.dropped_files)).into_iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect();
        for path in dropped {
            self.open_any(path, ctx);
        }
    }

    /// Open a project, or bring a mesh, a build script or a board outline
    /// into the open one, by the kind of file.
    pub fn open_any(&mut self, path: PathBuf, ctx: &egui::Context) {
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        match ext.as_str() {
            FILE_EXT => self.guarded(Pending::OpenFile(path), ctx),
            "mws" => self.run_script_file(&path),
            "kicad_pcb" => {
                if let Some(done) = self.api("import_board_outline", serde_json::json!({ "path": path })) {
                    self.selection = Self::added(&done);
                    self.zoom_fit();
                }
            }
            e if crate::forms_photo::ENDINGS.contains(&e) => crate::forms_photo::dropped(self, &path),
            e if gp_kernel::import::EXTENSIONS.contains(&e) => self.import_mesh_file(&path),
            _ => self.fail(trf("toast-drop-unknown", &[&path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())])),
        }
    }

    /// Bring in a model made elsewhere.
    pub fn import_mesh(&mut self) {
        let Some(path) = rfd::FileDialog::new().add_filter(tr("file-import-filter"), &gp_kernel::import::EXTENSIONS).pick_file() else {
            return;
        };
        self.import_mesh_file(&path);
    }

    pub fn import_mesh_file(&mut self, path: &Path) {
        crate::coffee::walk(self);
        if let Some(done) = self.api("import_mesh", serde_json::json!({ "path": path })) {
            self.selection = Self::added(&done);
            let mended = done["parts"].as_array().map_or(0, |a| a.iter().filter(|p| p["repaired"] == true).count());
            let lost: u64 = done["parts"].as_array().into_iter().flatten().filter_map(|p| p["faces_lost"].as_u64()).sum();
            let left_out: Vec<&str> = done["skipped"].as_array().into_iter().flatten().filter_map(|p| p["name"].as_str()).collect();
            self.zoom_fit();
            self.toast(trf(if mended > 0 { "toast-imported-mended" } else { "toast-imported" }, &[&self.selection.len(), &mended]), ToastKind::Good);
            if lost > 0 {
                self.toast(trf("toast-import-lost", &[&lost]), ToastKind::Bad);
            }
            if !left_out.is_empty() {
                self.toast(trf("toast-import-left-out", &[&left_out.len(), &left_out.iter().take(3).copied().collect::<Vec<_>>().join(", ")]), ToastKind::Bad);
            }
        }
    }

    /// A GIF of the model turning all the way round.
    pub fn record_turntable(&mut self, kind: &str) {
        let stem = self.stem();
        let Some(path) = rfd::FileDialog::new().add_filter(kind.to_uppercase(), &[kind]).set_file_name(format!("{stem}.{kind}")).save_file() else {
            return;
        };
        if let Some(done) = self.api("animate", serde_json::json!({ "path": path })) {
            self.toast(trf("toast-recorded", &[&done["frames"]]), ToastKind::Good);
        }
    }

    /// Every [x, y, z] stored under `key` anywhere in a command's answer.
    fn points(found: &serde_json::Value, key: &str) -> Vec<DVec3> {
        fn walk(v: &serde_json::Value, key: &str, out: &mut Vec<DVec3>) {
            let point = |v: &serde_json::Value| serde_json::from_value::<[f64; 3]>(v.clone()).ok().map(DVec3::from_array);
            match v {
                serde_json::Value::Object(map) => {
                    for (k, v) in map {
                        if k == key {
                            match point(v) {
                                Some(p) => out.push(p),
                                None => out.extend(v.as_array().into_iter().flatten().filter_map(point)),
                            }
                        } else {
                            walk(v, key, out);
                        }
                    }
                }
                serde_json::Value::Array(items) => items.iter().for_each(|v| walk(v, key, out)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        walk(found, key, &mut out);
        out.truncate(400);
        out
    }

    /// Run a command chosen in the command search. What it adds is selected.
    pub fn run_command(&mut self, tool: &str, args: serde_json::Value) -> Option<serde_json::Value> {
        let before = self.doc.parts.len();
        let done = self.api(tool, args)?;
        let added = Self::added(&done);
        if !added.is_empty() && added.iter().all(|id| self.doc.part(*id).is_some()) {
            self.selection = added;
            if self.doc.parts.len() > before && (tool.starts_with("add_") || tool.starts_with("import_")) {
                self.zoom_fit();
            }
        }
        let marks = [Self::points(&done, "spots"), Self::points(&done, "at")].concat();
        if !marks.is_empty() {
            self.marks = marks;
        }
        Some(done)
    }

    /// A drawing sheet of what is selected, or of everything.
    pub fn drawing_sheet(&mut self) {
        let stem = self.stem();
        let Some(path) = rfd::FileDialog::new().add_filter("SVG", &["svg"]).set_file_name(format!("{stem}.svg")).save_file() else {
            return;
        };
        let mut args = serde_json::json!({ "path": path, "title": stem, "language": if crate::i18n::language() == "ru" { "ru" } else { "en" } });
        if !self.selection.is_empty() {
            args["ids"] = serde_json::json!(self.selection);
        }
        if self.api("drawing_sheet", args).is_some() {
            self.toast(trf("toast-drawing-done", &[&path.display()]), ToastKind::Good);
            let _ = open_with_system(&path);
        }
    }

    /// A page that shows how what is selected, or everything, goes together.
    pub fn assembly_sheet(&mut self) {
        let stem = self.stem();
        let Some(path) = rfd::FileDialog::new().add_filter("HTML", &["html"]).set_file_name(format!("{stem}.html")).save_file() else {
            return;
        };
        let mut args = serde_json::json!({ "path": path, "language": if crate::i18n::language() == "ru" { "ru" } else { "en" } });
        if !self.selection.is_empty() {
            args["ids"] = serde_json::json!(self.selection);
        }
        if self.api("assembly_sheet", args).is_some() {
            self.toast(trf("toast-sheet-done", &[&path.display()]), ToastKind::Good);
            let _ = open_with_system(&path);
        }
    }

    /// Pieces that are laid out to print go together, and the other way.
    pub fn put_together(&mut self) {
        // One piece stands for all of its group.
        let groups: Vec<_> = self.doc.parts.iter().filter(|p| self.selection.contains(&p.id)).filter_map(|p| p.group).collect();
        let ids: Vec<Id> = self.doc.parts.iter().filter(|p| p.home.is_some() && (self.selection.contains(&p.id) || p.group.is_some_and(|g| groups.contains(&g)))).map(|p| p.id).collect();
        let args = if ids.is_empty() { serde_json::json!({}) } else { serde_json::json!({ "ids": ids }) };
        if let Some(v) = self.run_command("put_together", args) {
            self.toast(tr(if v["together"] == true { "toast-together" } else { "toast-laid-out" }), ToastKind::Good);
            if let Some(plates) = self.doc.laid_on() {
                crate::print::say_plates(self, &serde_json::json!({ "plates": plates.count }));
            }
        }
    }

    /// Write everything that is printed for a slicer and open it there. The
    /// file is a copy for the slicer only, so nobody is asked where to keep it.
    pub fn open_in_slicer(&mut self, index: usize) {
        let Some(slicer) = self.slicers.get(index).cloned() else { return };
        let Some((meshes, finishes, broken)) = self.export_ready(None) else { return };
        crate::coffee::walk(self);
        self.settings.print.slicer = slicer.name.to_owned();
        let dir = self.data_dir.join("handoff");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join(format!("{} - {}.3mf", self.stem(), slicer.name));
        let refs: Vec<(String, &TriMesh)> = meshes.iter().map(|(n, m)| (n.clone(), m)).collect();
        let plates = self.doc.laid_on().filter(|p| export::plates_of(&refs, p).iter().any(|n| *n > 0));
        // Without a project the colours still go over, and why is said.
        let mut without = None;
        let project = slicer.project.is_some_and(|kind| match kind.write(&slicer.exe, &crate::slicing::Job { parts: &refs, finishes: &finishes, plates: plates.as_ref() }, &path) {
            Ok(_) => true,
            Err(e) => {
                without = Some(e);
                false
            }
        });
        // Other slicers have one plate for a file: each gets its own, and the
        // first one is opened.
        let (mut path, mut several) = (path, 0);
        let written = if project {
            Ok(())
        } else if let Some(plates) = &plates {
            export::plate_files(export::Format::ThreeMf, &refs, &finishes, &[], plates).and_then(|files| {
                several = files.len();
                let stem = format!("{} - {}", self.stem(), slicer.name);
                for (i, (name, bytes)) in files.iter().enumerate().rev() {
                    let file = dir.join(format!("{stem} - {name}"));
                    licence::write(&file, bytes)?;
                    if i == 0 {
                        path = file;
                    }
                }
                Ok(())
            }).map_err(|e| e.to_string())
        } else {
            export::export_colored(&path, &refs, &finishes).map_err(|e| e.to_string())
        };
        match written.and_then(|()| crate::slicers::open(&slicer, &path).map_err(|e| trf("toast-slicer-failed", &[&slicer.name, &e]))) {
            Ok(()) if broken.is_empty() && let Some(why) = without => self.toast(trf("toast-slicer-without", &[&slicer.name, &why]), ToastKind::Info),
            Ok(()) if broken.is_empty() && several > 1 => self.toast(trf("toast-slicer-plates", &[&several, &slicer.name, &dir.display()]), ToastKind::Good),
            Ok(()) if broken.is_empty() => self.toast(trf("toast-slicer-opened", &[&slicer.name]), ToastKind::Good),
            Ok(()) => self.toast(trf("toast-exported-with-problems", &[&broken.join(", ")]), ToastKind::Bad),
            Err(e) => self.fail(e),
        }
    }

    /// Build what changed, as each frame does before anything is drawn.
    #[cfg(test)]
    pub fn build_parts(&mut self) {
        self.build_with(false);
    }

    /// As the window builds them, with the parts that overlap.
    #[cfg(test)]
    pub fn build_and_check(&mut self) {
        self.build_with(true);
    }

    #[cfg(test)]
    fn build_with(&mut self, check_clashes: bool) {
        let c = self.skin.text;
        let colors = crate::model::ViewColors { grid: c, grid_major: c, edge: c, beside: c, selected: c, hover: c, clash: c, axis_x: c, axis_y: c };
        let options = crate::model::DrawOptions { preview: None, paint: None, selection: Vec::new(), hover: None, lit: Vec::new(), focus: None, show_grid: true, show_edges: false, grid_step: 1.0, plate: [256.0; 2], plates: (1, 0.0), check_clashes, held: false, apart: self.apart.far, beside: self.settings.beside, colors };
        self.scene.show_project(self.tab_uid);
        self.scene.refresh(&self.doc, &self.fonts, &options);
    }

    pub fn copy_selection(&mut self) {
        if !self.selection.is_empty() {
            self.clipboard = self.doc.parts.iter().filter(|p| self.selection.contains(&p.id)).cloned().collect();
            self.clipboard_groups = self.doc.groups.clone();
        }
    }

    pub fn cut_selection(&mut self) {
        if !self.selection.is_empty() {
            self.copy_selection();
            self.delete_selection();
        }
    }

    /// Paste the copied parts, a step aside so they can be seen.
    pub fn paste(&mut self) {
        let step = self.settings.grid_step.max(1.0) * 10.0;
        let mut ids = Vec::new();
        let mut listed: Vec<(Id, Id)> = Vec::new();
        for part in self.clipboard.clone() {
            let mut transform = part.transform;
            transform.pos[0] += step;
            transform.pos[1] += step;
            let id = self.doc.add(part.shape, part.fill, transform);
            if let Some(new) = self.doc.part_mut(id) {
                new.name = part.name;
                new.color = part.color;
                new.material = part.material;
                new.surfaces = part.surfaces;
                new.form = part.form;
            }
            if let Some(group) = part.group {
                listed.push((group, id));
            }
            ids.push(id);
        }
        // Parts that were copied as a group arrive as a group. One part of
        // a group arrives on its own.
        for group in self.clipboard_groups.clone() {
            let members: Vec<Id> = listed.iter().filter(|(g, _)| *g == group.id).map(|(_, id)| *id).collect();
            if members.len() > 1 {
                self.doc.group_parts(&members, &group.name);
            }
        }
        if !ids.is_empty() {
            self.selection = ids;
        }
    }

    pub fn hide_selection(&mut self) {
        for p in self.doc.parts.iter_mut().filter(|p| self.selection.contains(&p.id)) {
            p.visible = false;
        }
        self.selection.clear();
    }

    /// Switch something on or off for the given parts, or for all of them.
    pub fn set_flag(&mut self, flag: Flag, ids: Option<&[Id]>, on: bool) {
        for p in self.doc.parts.iter_mut().filter(|p| ids.is_none_or(|l| l.contains(&p.id))) {
            *flag.of(p) = on != (flag == Flag::Hidden);
        }
        self.let_go_of_locked();
    }

    /// Is it on for this part?
    pub fn has_flag(part: &gp_kernel::scene::Part, flag: Flag) -> bool {
        match flag {
            Flag::Hidden => !part.visible,
            Flag::Locked => part.locked,
            Flag::SeeThrough => part.see_through,
        }
    }

    /// Is it on for every part?
    pub fn all_have(&self, flag: Flag) -> bool {
        !self.doc.parts.is_empty() && self.doc.parts.iter().all(|p| Self::has_flag(p, flag))
    }

    pub fn lock_selection(&mut self) {
        let ids = self.selection.clone();
        self.set_flag(Flag::Locked, Some(&ids), true);
    }

    /// See-through for the selection, or solid again if it all is already.
    pub fn see_through_selection(&mut self) {
        let ids = self.selection.clone();
        let on = self.doc.parts.iter().any(|p| ids.contains(&p.id) && !p.see_through);
        self.set_flag(Flag::SeeThrough, Some(&ids), on);
    }

    /// A locked part is never selected or edited, however it came to be so:
    /// by a click, an undo or another program.
    fn let_go_of_locked(&mut self) {
        let doc = &self.doc;
        let free = |id: Id| doc.part(id).is_some_and(|p| !p.locked);
        self.selection.retain(|id| free(*id));
        if self.mode == Mode::Edit && self.focus.is_some_and(|id| !free(id)) {
            self.toggle_mode();
        }
    }

    pub fn show_all(&mut self) {
        for p in &mut self.doc.parts {
            p.visible = true;
        }
    }

    /// Hide everything except the selection.
    pub fn isolate_selection(&mut self) {
        if !self.selection.is_empty() {
            for p in &mut self.doc.parts {
                p.visible = self.selection.contains(&p.id);
            }
        }
    }

    /// Look at the model from one side: 1 front, 2 back, 3 right, 4 left,
    /// 5 top, 6 bottom, 0 from the corner.
    pub fn look_from(&mut self, side: u8) {
        use std::f64::consts::{FRAC_PI_2, PI};
        let (yaw, pitch) = match side {
            1 => (-FRAC_PI_2, 0.0),
            2 => (FRAC_PI_2, 0.0),
            3 => (0.0, 0.0),
            4 => (PI, 0.0),
            5 => (-FRAC_PI_2, 1.55),
            6 => (-FRAC_PI_2, -1.55),
            _ => (-1.05, 0.5),
        };
        let cam = &mut self.views[self.active_view];
        cam.kind = crate::camera::ViewKind::Perspective;
        cam.yaw = yaw;
        cam.pitch = pitch;
    }

    /// Mirror images of what is selected, in place of it, across a plane
    /// through its middle: 0 left to right, 1 front to back, 2 up and down.
    pub fn mirror(&mut self, axis: usize) {
        let Some((lo, hi)) = self.scene.bounds(&self.doc, Some(&self.selection)) else { return };
        let mut normal = [0.0; 3];
        normal[axis] = 1.0;
        let middle = (lo + hi) / 2.0;
        let args = serde_json::json!({ "ids": self.selection, "normal": normal, "point": [middle.x, middle.y, middle.z], "keep_original": false });
        if let Some(done) = self.run_command("mirror_parts", args) {
            self.selection = done["ids"].as_array().into_iter().flatten().filter_map(serde_json::Value::as_u64).collect();
        }
    }

    /// Split parts made of separate bodies and lay everything (or the
    /// selection) out on the plate, as one undo step.
    pub fn split_parts(&mut self) {
        let fonts = SystemFonts::scan();
        let names = fonts.names().map(str::to_owned).collect();
        let mut session = gp_kernel::api::Session::new(Box::new(fonts), names);
        session.doc = self.doc.clone();
        session.printer = self.settings.print.conditions();
        // Locked parts stay where they are.
        let ids: Vec<Id> = if self.selection.is_empty() { self.doc.parts.iter().filter(|p| !p.locked).map(|p| p.id).collect() } else { self.selection.clone() };
        if ids.is_empty() {
            self.toast(tr("why-all-locked"), ToastKind::Info);
            return;
        }
        let mut args = crate::print::plate(self);
        if ids.len() != self.doc.parts.len() {
            args["ids"] = serde_json::json!(ids);
        }
        match session.call("split_parts", &args) {
            Ok(done) => {
                self.doc = session.doc;
                self.selection.clear();
                self.zoom_fit();
                let parts = done["parts"].as_u64().unwrap_or(0);
                self.toast(trf("toast-split-done", &[&parts]), ToastKind::Good);
                crate::print::say_plates(self, &done);
            }
            Err(e) => self.fail(e),
        }
    }

    // ---- tabs and session ------------------------------------------------

    fn take_tab(&mut self) -> Tab {
        crate::running::stop(self);
        Tab {
            uid: self.tab_uid,
            doc: std::mem::take(&mut self.doc),
            committed: std::mem::take(&mut self.committed),
            undo: std::mem::take(&mut self.undo),
            redo: std::mem::take(&mut self.redo),
            kept: self.kept.take(),
            path: self.path.take(),
            dirty: self.dirty,
            selection: std::mem::take(&mut self.selection),
            views: self.views,
            play_joint: self.play_joint.take(),
            accepted: std::mem::take(&mut self.print.accepted),
            exported_to: self.exported_to.take(),
        }
    }

    fn put_tab(&mut self, tab: Tab) {
        self.tab_uid = tab.uid;
        self.panels.stop_typing();
        self.doc = tab.doc;
        self.committed = tab.committed;
        self.undo = tab.undo;
        self.redo = tab.redo;
        self.kept = tab.kept;
        self.path = tab.path;
        self.dirty = tab.dirty;
        self.selection = tab.selection;
        self.views = tab.views;
        self.play_joint = tab.play_joint;
        self.print.accepted = tab.accepted;
        self.print.forget();
        self.exported_to = tab.exported_to;
        // The same numbers are other parts here.
        self.form = None;
        crate::strength::forget(self);
        self.draft = Draft::None;
        self.drop_drags();
        self.playing = false;
        self.apart = Default::default();
        self.mode = Mode::Object;
        self.focus = None;
    }

    pub fn switch_tab(&mut self, index: usize) {
        self.marks.clear();
        if index == self.active_tab || index >= self.tabs.len() {
            return;
        }
        let Some(next) = self.tabs[index].take() else { return };
        // The copy for recovery is only written for the project on screen.
        self.write_session();
        let current = self.take_tab();
        self.tabs[self.active_tab] = Some(current);
        self.active_tab = index;
        self.put_tab(next);
        self.autosave_due = true;
    }

    pub fn new_tab(&mut self, doc: Document, path: Option<PathBuf>) {
        self.write_session();
        let current = self.take_tab();
        self.tabs[self.active_tab] = Some(current);
        self.tabs.push(None);
        self.active_tab = self.tabs.len() - 1;
        self.tab_uid = self.next_uid;
        self.next_uid += 1;
        for (v, kind) in self.views.iter_mut().zip([ViewKind::Perspective, ViewKind::Top, ViewKind::Front, ViewKind::Right]) {
            *v = Camera::new(kind);
        }
        self.reset(doc, path);
    }

    /// Close a tab without asking; `guarded` asks first when it has unsaved work.
    pub fn close_tab(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        let uid = self.tabs[index].as_ref().map_or(self.tab_uid, |t| t.uid);
        saving::remove(self.session_file(uid));
        self.scene.forget_project(uid);
        if self.tabs.len() == 1 {
            // The last tab becomes an empty project.
            self.tab_uid = self.next_uid;
            self.next_uid += 1;
            self.reset(Document::default(), None);
            self.dirty = false;
            return;
        }
        if index == self.active_tab {
            let neighbour = if index + 1 < self.tabs.len() { index + 1 } else { index - 1 };
            self.switch_tab(neighbour);
        }
        self.tabs.remove(index);
        if self.active_tab > index {
            self.active_tab -= 1;
        }
        self.autosave_due = true;
    }

    /// Whether the project with this number is still open.
    pub fn has_tab(&self, uid: u64) -> bool {
        self.tab_index(uid).is_some()
    }

    pub fn tab_path(&self, index: usize) -> Option<&Path> {
        match self.tabs.get(index)? {
            Some(tab) => tab.path.as_deref(),
            None => self.path.as_deref(),
        }
    }

    pub fn tab_dirty(&self, index: usize) -> bool {
        match self.tabs.get(index) {
            Some(Some(tab)) => tab.dirty,
            Some(None) => self.dirty,
            None => false,
        }
    }

    fn set_dirty(&mut self, index: usize, dirty: bool) {
        match &mut self.tabs[index] {
            Some(tab) => tab.dirty = dirty,
            None => self.dirty = dirty,
        }
    }

    fn tab_doc(&self, index: usize) -> &Document {
        self.tabs[index].as_ref().map_or(&self.doc, |t| &t.doc)
    }

    /// The project on screen, told apart from the other tabs.
    pub fn tab_uid(&self) -> u64 {
        self.tab_uid
    }

    /// How many changes were made since the start, in every project. The
    /// list of steps to undo stops growing when it is full; this does not.
    pub fn changes(&self) -> u64 {
        self.changes
    }

    fn tab_uid_at(&self, index: usize) -> u64 {
        self.tabs[index].as_ref().map_or(self.tab_uid, |t| t.uid)
    }

    fn tab_index(&self, uid: u64) -> Option<usize> {
        (0..self.tabs.len()).find(|i| self.tab_uid_at(*i) == uid)
    }

    pub fn any_dirty(&self) -> bool {
        (0..self.tabs.len()).any(|i| self.tab_dirty(i))
    }

    pub fn tab_title(&self, index: usize) -> String {
        self.tab_path(index).and_then(|p| p.file_stem()).map_or_else(|| tr("untitled"), |n| n.to_string_lossy().into_owned())
    }

    fn session_file(&self, uid: u64) -> PathBuf {
        self.data_dir.join("session").join(format!("{uid}.{FILE_EXT}"))
    }

    /// Record which projects are open, and keep a copy of unsaved work, so
    /// the next start (or a start after a crash) continues where this left off.
    pub fn write_session(&self) {
        let file = self.session_file(self.tab_uid);
        if self.dirty {
            let doc = self.doc.clone();
            saving::write(file, move || doc.to_json().ok().map(String::into_bytes));
        } else {
            saving::remove(file);
        }
        let tabs = self
            .tabs
            .iter()
            .map(|slot| match slot {
                Some(t) => SessionTab { uid: t.uid, path: t.path.clone(), dirty: t.dirty },
                None => SessionTab { uid: self.tab_uid, path: self.path.clone(), dirty: self.dirty },
            })
            .collect();
        if let Ok(json) = serde_json::to_string_pretty(&Session { active: self.active_tab, tabs }) {
            saving::write(self.data_dir.join("session.json"), move || Some(json.into_bytes()));
        }
    }

    fn restore_session(&mut self) {
        saving::finish(&self.data_dir);
        let session: Session = std::fs::read_to_string(self.data_dir.join("session.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let read = |p: &Path| std::fs::read_to_string(p).ok().and_then(|s| Some((Document::from_json(&s).ok()?, s)));
        let mut restored = Vec::new();
        let mut recovered = false;
        for t in &session.tabs {
            // Unsaved work comes from its session copy; the rest from its file.
            let unsaved = if t.dirty { read(&self.session_file(t.uid)) } else { None };
            let doc = match (unsaved, &t.path) {
                (Some((doc, _)), path) => {
                    recovered = true;
                    // The steps are those up to the last time it was saved,
                    // and then one for all that came after.
                    let steps = path.as_ref().and_then(|p| read(p)).map_or_else(Default::default, |(saved, text)| {
                        let (mut undo, _, kept) = self.steps_of(&text);
                        if kept.is_some() && !same_design(&saved, &doc) {
                            undo.push(Step::of(saved, tr("steps-recovered")));
                        }
                        (undo, Vec::new(), kept)
                    });
                    Some((doc, true, steps))
                }
                (None, Some(path)) => read(path).map(|(d, text)| (d, false, self.steps_of(&text))),
                (None, None) => None,
            };
            if let Some((doc, dirty, steps)) = doc {
                restored.push((t.uid, doc, t.path.clone(), dirty, steps));
            }
        }
        // A copy left by a version before tabs existed.
        let old = recovery_path(&self.data_dir);
        // It is renamed, not deleted, in case an older copy of the program
        // is still running and relies on it.
        if let Some((doc, _)) = read(&old).filter(|d| !d.0.parts.is_empty()) {
            restored.push((0, doc, None, true, Default::default()));
            recovered = true;
            let _ = std::fs::rename(&old, old.with_extension("gpb.old"));
        }
        if restored.is_empty() {
            return;
        }
        self.next_uid = restored.iter().map(|r| r.0).max().unwrap_or(0) + 1;
        self.tabs.clear();
        for (uid, doc, path, dirty, (undo, redo, kept)) in restored {
            let uid = if uid == 0 {
                self.next_uid += 1;
                self.next_uid - 1
            } else {
                uid
            };
            self.tabs.push(Some(Tab {
                uid,
                committed: doc.clone(),
                doc,
                undo,
                redo,
                kept,
                path,
                dirty,
                selection: Vec::new(),
                views: self.views,
                play_joint: None,
                accepted: Vec::new(),
                exported_to: None,
            }));
        }
        self.active_tab = session.active.min(self.tabs.len() - 1);
        if let Some(tab) = self.tabs[self.active_tab].take() {
            self.put_tab(tab);
        }
        // Make sure every unsaved tab has its session copy on disk.
        let _ = std::fs::create_dir_all(self.data_dir.join("session"));
        for tab in self.tabs.iter().flatten().filter(|t| t.dirty) {
            let file = self.session_file(tab.uid);
            if !file.exists() {
                if let Ok(json) = tab.doc.to_json() {
                    let _ = export::write_atomic(&file, json.as_bytes());
                }
            }
        }
        self.write_session();
        if recovered {
            self.toast(tr("toast-recovered"), ToastKind::Good);
        }
    }

    fn note_recent(&mut self, path: &Path) {
        let text = path.to_string_lossy().into_owned();
        self.settings.recent.retain(|r| *r != text);
        self.settings.recent.insert(0, text);
        self.settings.recent.truncate(12);
    }

    // ---- workspaces ------------------------------------------------------

    fn layout(&self, name: String) -> Workspace {
        let s = &self.settings;
        Workspace {
            name,
            four_views: s.four_views,
            show_right_panel: s.show_right_panel,
            float_parts: false,
            float_properties: false,
            float_motion: false,
            dock: Some(s.dock),
            view_layout: Some(s.view_layout),
        }
    }

    /// Keep the current arrangement in the workspace that is in use, then
    /// switch to another.
    pub fn set_workspace(&mut self, index: usize) {
        let current = self.settings.workspace;
        if let Some(name) = self.settings.workspaces.get(current).map(|w| w.name.clone()) {
            self.settings.workspaces[current] = self.layout(name);
        }
        let Some(w) = self.settings.workspaces.get(index).cloned() else { return };
        let s = &mut self.settings;
        s.workspace = index;
        s.four_views = w.four_views;
        s.show_right_panel = w.show_right_panel;
        s.dock = w.dock.unwrap_or_else(|| crate::dock::Layout::from_floats(w.float_parts, w.float_properties, w.float_motion));
        if let Some(layout) = w.view_layout {
            s.view_layout = layout;
        }
    }

    pub fn add_workspace(&mut self) {
        let name = format!("{} {}", tr("workspace"), self.settings.workspaces.len() + 1);
        let w = self.layout(name);
        self.settings.workspaces.push(w);
        self.settings.workspace = self.settings.workspaces.len() - 1;
    }

    pub fn remove_workspace(&mut self, index: usize) {
        if self.settings.workspaces.len() > 1 && index < self.settings.workspaces.len() {
            self.settings.workspaces.remove(index);
            let last = self.settings.workspaces.len() - 1;
            self.settings.workspace = self.settings.workspace.min(last);
            let now = self.settings.workspace;
            self.settings.workspace = usize::MAX;
            self.set_workspace(now);
        }
    }

    // ---- modes -------------------------------------------------------------

    /// Go between working on whole parts and editing one part.
    pub fn toggle_mode(&mut self) {
        match self.mode {
            Mode::Edit => {
                self.mode = Mode::Object;
                self.focus = None;
            }
            Mode::Object => match self.selection.first().copied() {
                Some(id) => self.enter_edit(id),
                None => self.toast(tr("toast-select-one"), ToastKind::Info),
            },
        }
        if let Some(drag) = self.drag.take() {
            self.settle_copy(drag.moved);
        }
        self.select_drag = None;
    }

    pub fn enter_edit(&mut self, id: Id) {
        self.mode = Mode::Edit;
        self.focus = Some(id);
        self.selection = vec![id];
        self.set_tool(Tool::Select);
    }

    // ---- other apps ----------------------------------------------------

    /// Listen where a test says instead of where other programs look; nowhere
    /// for an empty path.
    #[cfg(test)]
    pub(crate) fn listen_at(&mut self, dir: &Path) {
        self.inbox = None;
        self.settings.accept_files = !dir.as_os_str().is_empty();
        if self.settings.accept_files {
            self.inbox = crate::link::Inbox::start_in(dir.to_owned(), || {});
        }
    }

    /// Keep the inbox in step with the setting, and open what it received.
    pub fn link(&mut self, ctx: &egui::Context) {
        if self.settings.accept_files != self.inbox.is_some() {
            self.inbox = if self.settings.accept_files {
                let wake = self.wake.clone();
                crate::link::Inbox::start(move || wake.request_repaint())
            } else {
                None
            };
            if self.inbox.is_none() && self.settings.accept_files {
                // Could not listen; do not retry every frame.
                self.settings.accept_files = false;
                self.log(Level::Warning, "log-link", tr("log-link-deaf"));
            } else if let Some(port) = self.inbox.as_ref().map(|i| i.port) {
                self.log(Level::Detail, "log-link", trf("log-link-on", &[&port]));
            }
        }
        if self.guest.is_some() && !(self.settings.guests && self.settings.accept_files) {
            crate::together::leave(self);
        }
        while let Some(ask) = self.held.take().or_else(|| self.inbox.as_ref().and_then(crate::link::Inbox::poll)) {
            if ask.until < std::time::Instant::now() {
                continue;
            }
            match ask.want {
                crate::link::Want::Live(what) => {
                    if crate::together::must_wait(self, &what) {
                        self.held = Some(crate::link::Ask { want: crate::link::Want::Live(what), ..ask });
                        ctx.request_repaint_after(std::time::Duration::from_millis(50));
                        break;
                    }
                    let made = crate::together::answer(self, &what);
                    if let Some(reply) = ask.reply {
                        let _ = reply.send(made);
                    }
                }
                crate::link::Want::Open(path) => {
                    self.log(Level::Info, "log-link", trf("log-link-open", &[&path.display()]));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    self.open_any(path, ctx);
                }
                crate::link::Want::Export(path) => {
                    // Nothing may have been drawn since the last change.
                    self.scene.build(&self.doc, &self.fonts);
                    let made = self.write_model(&path);
                    match &made {
                        Ok(parts) => self.log(Level::Info, "log-link", trf("log-link-export", &[&parts.len(), &path.display()])),
                        Err(e) => self.log(Level::Error, "log-link", e.as_str()),
                    }
                    if let Some(reply) = ask.reply {
                        let _ = reply.send(made.map(|parts| serde_json::json!({"ok": true, "path": path, "parts": parts})));
                    }
                }
            }
        }
    }

    /// Write the selection, or everything shown, to a mesh file. Returns
    /// the names of the parts written.
    pub(crate) fn write_model(&self, path: &Path) -> Result<Vec<String>, String> {
        let (meshes, finishes, _) = self.export_meshes(self.chosen());
        if meshes.is_empty() {
            return Err(tr("toast-nothing-to-export"));
        }
        let refs: Vec<(String, &TriMesh)> = meshes.iter().map(|(n, m)| (n.clone(), m)).collect();
        let exacts = crate::exporting::exacts(self, !self.selection.is_empty());
        export::bytes_exact(export::Format::from_path(path), &refs, &finishes, &exacts).and_then(|b| licence::write(path, &b)).map_err(|e| e.to_string())?;
        Ok(meshes.into_iter().map(|m| m.0).collect())
    }

    /// Hand the design to Blender, in its colours and at its real size.
    pub fn send_to_blender(&mut self) {
        use crate::link::{BlenderError, Sent};
        let stem = self.stem();
        let dir = crate::link::exchange_dir("blender");
        let _ = std::fs::create_dir_all(&dir);
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
        let file = dir.join(format!("{}-{stamp}.glb", export::safe_name(&stem)));
        if let Err(e) = self.write_model(&file) {
            self.toast(e, ToastKind::Info);
            return;
        }
        let mut outcome = crate::link::send_to_blender(&file, &self.settings.blender_exe);
        if outcome == Err(BlenderError::NotInstalled) {
            // Ask once where it is, and remember.
            let Some(exe) = rfd::FileDialog::new().set_title(tr("blender-locate")).pick_file() else {
                self.toast(tr("toast-blender-missing"), ToastKind::Info);
                return;
            };
            self.settings.blender_exe = exe.to_string_lossy().into_owned();
            outcome = crate::link::send_to_blender(&file, &self.settings.blender_exe);
        }
        match outcome {
            Ok(Sent::ToWindow) => self.toast(tr("toast-blender-sent"), ToastKind::Good),
            Ok(Sent::Started) => self.toast(tr("toast-blender-started"), ToastKind::Good),
            Err(BlenderError::NotInstalled) => self.toast(tr("toast-blender-missing"), ToastKind::Info),
            Err(BlenderError::Other(e)) => self.fail(trf("toast-blender-failed", &[&e])),
        }
    }

    /// Write the design as 3MF and hand it to Meshwright for checking.
    pub fn send_to_meshwright(&mut self) {
        use crate::link::{MeshwrightError, Sent};
        let (meshes, finishes, _) = self.export_meshes(self.chosen());
        if meshes.is_empty() {
            self.toast(tr("toast-nothing-to-export"), ToastKind::Info);
            return;
        }
        let stem = self.stem();
        let dir = self.data_dir.join("handoff");
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join(format!("{stem}.3mf"));
        let refs: Vec<(String, &TriMesh)> = meshes.iter().map(|(n, m)| (n.clone(), m)).collect();
        if let Err(e) = export::export_colored(&file, &refs, &finishes) {
            self.fail(trf("toast-save-failed", &[&e]));
            return;
        }
        let mut outcome = crate::link::send_to_meshwright(&file, &self.settings.meshwright_exe);
        if outcome == Err(MeshwrightError::NotInstalled) {
            // Ask once where it is, and remember.
            let picked = rfd::FileDialog::new().set_title(tr("meshwright-locate")).pick_file();
            let Some(exe) = picked else {
                self.toast(tr("toast-meshwright-missing"), ToastKind::Info);
                return;
            };
            self.settings.meshwright_exe = exe.to_string_lossy().into_owned();
            outcome = crate::link::send_to_meshwright(&file, &self.settings.meshwright_exe);
        }
        match outcome {
            Ok(Sent::ToWindow) => self.toast(tr("toast-meshwright-sent"), ToastKind::Good),
            Ok(Sent::Started) => self.toast(tr("toast-meshwright-started"), ToastKind::Good),
            Err(MeshwrightError::TurnedOff) => self.toast(tr("toast-meshwright-off"), ToastKind::Info),
            Err(MeshwrightError::NotInstalled) => self.toast(tr("toast-meshwright-missing"), ToastKind::Info),
            Err(MeshwrightError::Other(e)) => self.fail(trf("toast-meshwright-failed", &[&e])),
        }
    }

    // ---- editing -------------------------------------------------------

    /// Where a tool's window opens: over the view, clear of the menus.
    pub fn dialog_pos(&self) -> egui::Pos2 {
        self.view_rects[self.active_view].left_top() + egui::vec2(12.0, 44.0)
    }

    /// Choose the grid step; choosing one also turns snapping on.
    pub fn set_grid(&mut self, step: f64) {
        self.settings.grid_step = step.clamp(0.1, 100.0);
        self.settings.snap = true;
    }

    pub fn snap(&self, v: f64, free: bool) -> f64 {
        if self.settings.snap && !free && self.settings.grid_step > 0.0 {
            (v / self.settings.grid_step).round() * self.settings.grid_step
        } else {
            v
        }
    }

    pub fn snap_point(&self, p: DVec3, free: bool) -> DVec3 {
        DVec3::new(self.snap(p.x, free), self.snap(p.y, free), self.snap(p.z, free))
    }

    /// On the grid along a wall, but never off the wall.
    pub fn snap_on_wall(&self, p: DVec3, normal: DVec3, free: bool) -> DVec3 {
        let Some(axis) = (0..3).find(|i| normal[*i].abs() > 0.999) else { return p };
        let mut on = self.snap_point(p, free);
        on[axis] = p[axis];
        on
    }

    /// The shape a primitive tool makes with the current options.
    pub fn shape_for(&self, tool: Tool) -> Option<Shape> {
        let p = &self.settings.params;
        Some(match tool {
            Tool::Box => Shape::Box { size: p.size },
            Tool::Cylinder => Shape::Cylinder { radius: p.radius, top_radius: p.radius, height: p.height, segments: p.segments },
            Tool::Cone => Shape::Cylinder { radius: p.radius, top_radius: p.top_radius, height: p.height, segments: p.segments },
            Tool::Sphere => Shape::Sphere { radius: p.radius, segments: p.segments },
            Tool::Ellipsoid => Shape::Ellipsoid { radii: p.radii, segments: p.segments },
            Tool::Pyramid => Shape::Pyramid { sides: p.sides.max(3), radius: p.radius, top_scale: 0.0, height: p.height },
            Tool::Prism => Shape::Pyramid { sides: p.sides.max(3), radius: p.radius, top_scale: 1.0, height: p.height },
            Tool::Text => Shape::Text { text: p.text.clone(), font: p.font.clone(), size: p.text_size, height: p.text_height, style: p.text_style },
            _ => return None,
        })
    }

    pub fn place(&mut self, tool: Tool, at: DVec3) {
        let Some(shape) = self.shape_for(tool) else { return };
        let fill = if shape.supports_shell() { self.settings.params.fill() } else { Fill::Solid };
        let id = self.doc.add(shape, fill, Transform::at([at.x, at.y, at.z.max(0.0)]));
        self.selection = vec![id];
        self.set_tool(Tool::Select);
    }

    /// The same on the surface of a part: what stands up on the plate stands
    /// out from it there, and on a wall it is the right way up.
    pub fn place_on(&mut self, tool: Tool, hit: DVec3, normal: DVec3, free: bool) {
        let before = self.doc.parts.len();
        self.place(tool, hit);
        let Some(part) = self.doc.parts.get_mut(before) else { return };
        let out = normal.normalize_or(DVec3::Z);
        let up = if out.z.abs() > 0.999 { DVec3::Y } else { DVec3::Z };
        let across = up.cross(out).normalize();
        let turn = gp_kernel::glam::DMat3::from_cols(across, out.cross(across), out);
        let id = part.id;
        let at = self.snap_on_wall(hit, normal, free);
        if let Some(part) = self.doc.part_mut(id) {
            part.transform = gp_kernel::scene::to_transform(&gp_kernel::glam::DMat4::from_mat3_translation(turn, at));
            // Where the mouse meets a surface is never quite exact, and a
            // gap as thin as that is still a gap for who prints it.
            part.transform.pos = part.transform.pos.map(|v| (v * 1e6).round() / 1e6);
        }
    }

    /// Finish the shape being drawn.
    pub fn commit_draft(&mut self) {
        let Draft::Pull { profile, origin, height, wall, kind, .. } = std::mem::replace(&mut self.draft, Draft::None) else {
            return;
        };
        let is_wall = matches!(profile, Profile::Path { .. });
        let tall = height.max(0.01);
        // A shape tool makes its own kind of part with the sizes drawn, so
        // the sizes stay editable as a box, a cylinder and so on.
        let drawn = match (self.shape_for(kind), &profile) {
            (Some(Shape::Box { .. }), Profile::Rect { w, h, .. }) => Some(Shape::Box { size: [*w, *h, tall] }),
            (Some(Shape::Cylinder { radius, top_radius, segments, .. }), Profile::Ellipse { rx, .. }) => {
                let top = if radius > 0.0 { rx * top_radius / radius } else { *rx };
                Some(Shape::Cylinder { radius: *rx, top_radius: top, height: tall, segments })
            }
            (Some(Shape::Sphere { segments, .. }), Profile::Ellipse { rx, .. }) => Some(Shape::Sphere { radius: *rx, segments }),
            (Some(Shape::Ellipsoid { segments, .. }), Profile::Ellipse { rx, ry }) => Some(Shape::Ellipsoid { radii: [*rx, *ry, tall / 2.0], segments }),
            (Some(Shape::Pyramid { sides, top_scale, .. }), Profile::Ellipse { rx, .. }) => Some(Shape::Pyramid { sides, radius: *rx, top_scale, height: tall }),
            _ => None,
        };
        let drawn = drawn.or_else(|| crate::pen::pulled(self, &profile, tall));
        let shape = drawn.unwrap_or(Shape::Extrude {
            profile,
            height: tall,
            top_scale: 1.0,
            twist_deg: 0.0,
            segments: self.settings.params.segments,
        });
        let fill = if wall > 0.0 && !is_wall && shape.supports_shell() {
            Fill::Shell { wall, open_top: self.settings.params.open_top, infill: self.settings.params.infill / 100.0 }
        } else {
            Fill::Solid
        };
        let turn = self.draft_turn;
        let (shape, place) = match shape {
            // These stand upright whatever side they are drawn from, so
            // that their width, depth and height mean what they say.
            Shape::Box { size } => {
                let size = across(turn, size);
                let middle = turn * (origin + DVec3::Z * tall / 2.0);
                (Shape::Box { size }, Transform::at((middle - DVec3::Z * size[2] / 2.0).to_array()))
            }
            Shape::Ellipsoid { radii, segments } => {
                let middle = turn * (origin + DVec3::Z * radii[2]);
                let radii = across(turn, radii);
                (Shape::Ellipsoid { radii, segments }, Transform::at((middle - DVec3::Z * radii[2]).to_array()))
            }
            Shape::Sphere { radius, segments } => {
                let middle = turn * (origin + DVec3::Z * radius);
                (Shape::Sphere { radius, segments }, Transform::at((middle - DVec3::Z * radius).to_array()))
            }
            other => (other, gp_kernel::scene::to_transform(&DMat4::from_rotation_translation(turn, turn * origin))),
        };
        let clean = |v: f64| (v * 1e6).round() / 1e6 + 0.0;
        let place = Transform { pos: place.pos.map(clean), ..place };
        let id = self.doc.add(shape, fill, place);
        self.settings.params.height = height;
        self.selection = vec![id];
        // Like every other shape: once made, go back to selecting.
        self.set_tool(Tool::Select);
    }

    pub fn delete_selection(&mut self) {
        // While the shape is edited, it is about the picked points, lines
        // or faces, never about the whole part.
        if self.mode == Mode::Edit {
            crate::edit::apply(self, crate::edit::Op::Remove);
            return;
        }
        if !self.selection.is_empty() {
            self.doc.remove(&self.selection);
            self.selection.clear();
        }
    }

    pub fn duplicate_selection(&mut self) {
        if !self.selection.is_empty() {
            let step = self.settings.grid_step.max(1.0) * 10.0;
            self.selection = self.doc.duplicate(&self.selection, [step, step, 0.0]);
        }
    }

    /// Copies that share their shape with the original from now on.
    pub fn duplicate_linked(&mut self) {
        self.doc.link(&self.selection);
        self.duplicate_selection();
    }

    /// The selected parts are changed on their own from now on.
    pub fn let_go_of_copies(&mut self) {
        self.doc.let_go(&self.selection);
    }

    /// Alt on a drag: leave the selected parts where they are and carry
    /// on with copies of them.
    pub fn copy_for_drag(&mut self) {
        if self.selection.is_empty() {
            return;
        }
        let from = self.selection.clone();
        self.selection = self.doc.duplicate(&from, [0.0; 3]);
        self.drag_copies = self.selection.clone();
        self.drag_copy = Some(from);
    }

    /// The drag is over. Copies that never left their originals are taken
    /// away again, so a stray Alt-click leaves no hidden twin.
    pub fn settle_copy(&mut self, moved: bool) {
        crate::pieces::settle_copy(self, moved);
        let Some(from) = self.drag_copy.take() else { return };
        if moved {
            self.toast(trf("toast-copied", &[&self.drag_copies.len()]), ToastKind::Info);
        } else {
            // By their own numbers: the selection may be another by now.
            self.doc.remove(&self.drag_copies);
            self.selection = from.into_iter().filter(|id| self.doc.part(*id).is_some()).collect();
        }
        self.drag_copies.clear();
    }

    /// Copies of the selected parts in a row: each one `offset` further
    /// and turned `turn` more than the one before.
    pub fn make_copies(&mut self) {
        let (offset, turn, count) = (self.copy_offset, self.copy_turn, self.copy_count.clamp(1, 200));
        if self.selection.is_empty() {
            return;
        }
        let from = self.selection.clone();
        if self.copy_linked {
            self.doc.link(&from);
        }
        let mut last = Vec::new();
        for n in 1..=count {
            let k = f64::from(n);
            last = self.doc.duplicate(&from, [offset[0] * k, offset[1] * k, offset[2] * k]);
            for id in &last {
                if let Some(p) = self.doc.part_mut(*id) {
                    for a in 0..3 {
                        p.transform.rot_deg[a] += turn[a] * k;
                    }
                }
            }
        }
        self.selection = last;
        self.toast(trf("toast-copied", &[&(from.len() * count as usize)]), ToastKind::Info);
    }

    pub fn select_all(&mut self) {
        self.selection = self.doc.parts.iter().filter(|p| p.visible && !p.locked).map(|p| p.id).collect();
    }

    pub fn combine(&mut self, op: BoolOp) {
        match self.doc.combine(&self.selection, op) {
            Ok(id) => self.selection = vec![id],
            Err(_) => self.toast(tr("toast-select-two"), ToastKind::Info),
        }
    }

    pub fn separate(&mut self) {
        let mut out = Vec::new();
        for id in self.selection.clone() {
            out.extend(self.doc.separate(id));
        }
        if out.is_empty() {
            self.toast(tr("toast-nothing-to-separate"), ToastKind::Info);
        } else {
            self.selection = out;
        }
    }

    pub fn rotate_selection(&mut self, axis: usize, degrees: f64) {
        for id in self.selection.clone() {
            if let Some(p) = self.doc.part_mut(id) {
                p.transform.rot_deg[axis] = (p.transform.rot_deg[axis] + degrees).rem_euclid(360.0);
            }
        }
    }

    /// Lower (or raise) the selection so it rests on the plate.
    pub fn drop_to_plate(&mut self) {
        for id in self.selection.clone() {
            let Some((lo, _)) = self.scene.bounds(&self.doc, Some(&[id])) else { continue };
            if let Some(p) = self.doc.part_mut(id) {
                p.transform.pos[2] -= lo.z;
            }
        }
    }

    pub fn add_joint(&mut self, kind: JointKind) {
        let Some(&id) = self.selection.first() else {
            self.toast(tr("toast-select-one"), ToastKind::Info);
            return;
        };
        let Some(part) = self.doc.part(id) else { return };
        let origin = part.transform.pos;
        // A part that has a joint gets one more: it then moves in both ways.
        let joint = self.doc.add_another_joint(id, kind, origin, [0.0, 0.0, 1.0]);
        self.play_joint = Some(joint);
        self.settings.show_right_panel = true;
    }

    /// Run a build script on top of the open project, as one undo step.
    pub fn run_script(&mut self) {
        let Some(path) = rfd::FileDialog::new().add_filter(tr("file-script-filter"), &["mws", "txt"]).pick_file() else {
            return;
        };
        self.run_script_file(&path);
    }

    pub fn run_script_file(&mut self, path: &Path) {
        let fonts = SystemFonts::scan();
        let names = fonts.names().map(str::to_owned).collect();
        let mut session = gp_kernel::api::Session::new(Box::new(fonts), names);
        session.doc = self.doc.clone();
        session.printer = self.settings.print.conditions();
        match session.call("run_script", &serde_json::json!({ "path": path })) {
            Ok(_) => {
                self.doc = session.doc;
                self.selection.clear();
                self.zoom_fit();
                self.toast(tr("toast-script-done"), ToastKind::Good);
            }
            Err(e) => self.fail(e),
        }
    }

    pub fn zoom_fit(&mut self) {
        // What has just come in is not built yet.
        self.scene.build(&self.doc, &self.fonts);
        let ids = (!self.selection.is_empty()).then_some(self.selection.as_slice());
        // What an open form will make is what one wants to see.
        let coming = crate::forms::preview(self).and_then(|p| p.bounds());
        let bounds = coming.or_else(|| self.scene.seen(&self.doc, ids)).or_else(|| self.scene.seen(&self.doc, None));
        // With nothing chosen, what stands beside the parts to compare.
        let beside = self.scene.beside().filter(|_| self.selection.is_empty());
        let bounds = match (bounds, beside) {
            (Some((lo, hi)), Some((a, b))) => Some((lo.min(a), hi.max(b))),
            (one, other) => one.or(other),
        };
        let (lo, hi) = bounds.unwrap_or((DVec3::new(-60.0, -60.0, 0.0), DVec3::new(60.0, 60.0, 40.0)));
        for v in &mut self.views {
            v.fit(lo, hi);
        }
    }

    /// Advance a playing motion by `dt` seconds.
    pub fn tick(&mut self, dt: f64) {
        crate::apart::tick(self, dt);
        if self.showing.is_some() {
            crate::running::tick(self, dt);
            return;
        }
        if !self.playing {
            return;
        }
        let Some(joint) = self.play_joint.and_then(|id| self.doc.joints.iter().find(|j| j.id == id)).cloned() else {
            self.playing = false;
            return;
        };
        let mut value = joint.value + self.play_speed * dt;
        if joint.limited {
            let (lo, hi) = (joint.min.min(joint.max), joint.max.max(joint.min));
            if value > hi || value < lo {
                // Swing back and forth between the limits.
                self.play_speed = -self.play_speed;
                value = value.clamp(lo, hi);
            }
        } else if joint.kind == JointKind::Hinge {
            // Back to nothing only where all that follows has come round too:
            // a wheel on a belt or a slow output would jump otherwise.
            value = value.rem_euclid(360.0 * turns_to_repeat(&self.doc, joint.id));
        }
        self.doc.drive(joint.id, value);
    }
}

/// After how many turns of a hinge everything that follows it stands as at
/// first. Up to a few thousand; more look like never.
fn turns_to_repeat(doc: &Document, joint: Id) -> f64 {
    let mut ratios = vec![(joint, 1.0)];
    let mut i = 0;
    while let Some((lead, ratio)) = ratios.get(i).copied() {
        i += 1;
        for l in doc.links.iter().filter(|l| l.driver == lead) {
            if !ratios.iter().any(|r| r.0 == l.driven) {
                ratios.push((l.driven, ratio * l.ratio));
            }
        }
    }
    let whole = |v: f64| (v - v.round()).abs() < 1e-4;
    let mut turns = 1.0f64;
    // Belts and chains too: an odd sprocket has another link in front of it
    // after one turn.
    let belts: Vec<(Id, f64)> = doc.belt_repeats().into_iter().filter_map(|(id, times)| ratios.iter().find(|r| r.0 == id).map(|r| (id, r.1 * times))).collect();
    for (id, ratio) in ratios.into_iter().chain(belts) {
        if !doc.joints.iter().any(|j| j.id == id && j.kind == JointKind::Hinge) || whole(ratio * turns) {
            continue;
        }
        let Some(more) = (2..=5000).map(f64::from).find(|n| whole(ratio * turns * n)) else { return 10_000.0 };
        turns *= more;
        if turns > 10_000.0 {
            return 10_000.0;
        }
    }
    turns
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Key, Modifiers};

    #[test]
    fn a_turning_drive_starts_again_only_where_all_wheels_have_come_round() {
        use gp_kernel::scene::Link;
        let mut doc = Document::default();
        let mut joint = || {
            let part = doc.add(Shape::Box { size: [1.0; 3] }, gp_kernel::shape::Fill::Solid, Transform::default());
            doc.add_joint(part, JointKind::Hinge, [0.0; 3], [0.0, 0.0, 1.0])
        };
        let (a, b, c) = (joint(), joint(), joint());
        assert_eq!(turns_to_repeat(&doc, a), 1.0);
        doc.links.push(Link::plain(a, b, -20.0 / 45.0));
        assert_eq!(turns_to_repeat(&doc, a), 9.0);
        doc.links.push(Link::plain(b, c, 0.5));
        assert_eq!(turns_to_repeat(&doc, a), 9.0);
        doc.links.push(Link::plain(a, c, 1.0));
        assert_eq!(turns_to_repeat(&doc, b), 2.0);
    }

    #[test]
    fn a_chain_plays_on_without_a_jump() {
        let (mut app, _, dir) = app("chain");
        // After one turn of 13 teeth a wide link is where a narrow one was.
        app.api("add_chain_drive", serde_json::json!({"driver_teeth": 13, "driven_teeth": 13})).unwrap();
        let lead = app.doc.joints[0].id;
        assert_eq!(turns_to_repeat(&app.doc, lead), 2.0);
        let chain = |app: &App| app.doc.parts.last().unwrap().shape.clone();
        let laid = chain(&app);
        (app.playing, app.play_joint, app.play_speed) = (true, Some(lead), 90.0);
        app.tick(0.5);
        assert!(chain(&app) != laid);
        for _ in 0..15 {
            app.tick(0.5);
        }
        assert!(chain(&app) == laid, "two turns later it looks the same");
        let _ = std::fs::remove_dir_all(dir);
    }


    /// An app in a folder of its own, and the folder.
    fn app(name: &str) -> (App, egui::Context, PathBuf) {
        let dir = std::env::temp_dir().join(format!("mechwright-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let ctx = egui::Context::default();
        let settings = Settings { language: "en".into(), autosave: false, ..Settings::default() };
        (App::build(&ctx, false, dir.join("home"), settings), ctx, dir)
    }

    /// Put `boxes` boxes in the front project, as unsaved work.
    fn fill(app: &mut App, boxes: usize) {
        for i in 0..boxes {
            app.api("add_box", serde_json::json!({"width": 10, "depth": 10, "height": 10, "position": [i * 5, 0, 0]})).unwrap();
        }
        app.dirty = true;
    }

    fn parts_in(path: &Path) -> usize {
        Document::from_json(&std::fs::read_to_string(path).unwrap()).unwrap().parts.len()
    }

    /// Three unsaved projects: a.gpb, one without a file, and c.gpb in front.
    fn three(name: &str) -> (App, egui::Context, PathBuf) {
        let (mut app, ctx, dir) = app(name);
        app.path = Some(dir.join("a.gpb"));
        fill(&mut app, 1);
        app.new_tab(Document::default(), None);
        fill(&mut app, 2);
        app.new_tab(Document::default(), Some(dir.join("c.gpb")));
        fill(&mut app, 3);
        (app, ctx, dir)
    }

    #[test]
    fn quitting_saves_every_project_not_only_the_one_in_front() {
        let (mut app, ctx, dir) = three("quit");
        app.guarded(Pending::Quit, &ctx);
        assert_eq!(app.confirm_discard.as_ref().unwrap().projects.len(), 3);
        app.answer_unsaved(true, &ctx, |_, _| Some(dir.join("b.gpb")));
        assert!(app.confirm_discard.is_none() && !app.any_dirty());
        assert_eq!(["a.gpb", "b.gpb", "c.gpb"].map(|f| parts_in(&dir.join(f))), [1, 2, 3]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn giving_up_on_a_file_name_loses_nothing() {
        let (mut app, ctx, dir) = three("cancel");
        app.guarded(Pending::Quit, &ctx);
        // The last one is unticked, and no name is chosen for the second.
        app.confirm_discard.as_mut().unwrap().projects[2].save = false;
        app.answer_unsaved(true, &ctx, |_, _| None);
        let left = app.confirm_discard.as_ref().expect("still asking");
        assert_eq!(left.projects.iter().map(|p| p.save).collect::<Vec<_>>(), [true, false], "the ticks are kept");
        assert!(app.tab_dirty(1) && app.tab_dirty(2), "neither is given up");
        assert_eq!(parts_in(&dir.join("a.gpb")), 1);
        // Now an answer that goes through: the unticked one is not written.
        app.answer_unsaved(true, &ctx, |_, _| Some(dir.join("b.gpb")));
        assert!(app.confirm_discard.is_none() && dir.join("b.gpb").exists() && !dir.join("c.gpb").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn closing_a_project_behind_saves_that_one() {
        let (mut app, ctx, dir) = three("close");
        app.guarded(Pending::CloseTab(0), &ctx);
        assert_eq!(app.confirm_discard.as_ref().unwrap().projects.len(), 1);
        app.answer_unsaved(true, &ctx, |_, _| None);
        assert_eq!(parts_in(&dir.join("a.gpb")), 1);
        assert!(!dir.join("c.gpb").exists(), "the front project is left alone");
        assert_eq!((app.tabs.len(), app.active_tab, app.doc.parts.len(), app.dirty), (2, 1, 3, true));
        let _ = std::fs::remove_dir_all(dir);
    }

    fn press(app: &mut App, ctx: &egui::Context, modifiers: Modifiers, key: Key) {
        let event = egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
        let input = egui::RawInput { events: vec![egui::Event::ModifiersChanged(modifiers), event], ..Default::default() };
        ctx.run_ui(input, |ui| crate::ui::shortcuts(app, ui)).textures_delta.clear();
    }

    #[test]
    fn keys_in_a_window_of_its_own_reach_the_design() {
        let (mut app, ctx, dir) = app("passed");
        fill(&mut app, 3);
        app.end_frame(&ctx);
        app.select_all();
        let key = |key, modifiers| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
        // The other window has the keyboard; this one gets nothing itself.
        let there = |app: &mut App, event: egui::Event| {
            let other = egui::Context::default();
            other.run_ui(egui::RawInput { events: vec![event], ..Default::default() }, |ui| crate::ui::pass_keys(app, ui.ctx())).textures_delta.clear();
            ctx.run_ui(egui::RawInput::default(), |ui| crate::ui::shortcuts(app, ui)).textures_delta.clear();
            app.end_frame(&ctx);
        };
        there(&mut app, key(Key::Delete, Modifiers::NONE));
        assert!(app.doc.parts.is_empty());
        there(&mut app, key(Key::Z, Modifiers { ctrl: true, command: true, ..Default::default() }));
        assert_eq!(app.doc.parts.len(), 3);
        assert!(app.passed.0.is_empty());
        // While a number is typed there, Delete is meant for the number.
        app.select_all();
        app.passed = (vec![key(Key::Delete, Modifiers::NONE)], true);
        ctx.run_ui(egui::RawInput::default(), |ui| crate::ui::shortcuts(&mut app, ui)).textures_delta.clear();
        assert_eq!(app.doc.parts.len(), 3);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn making_the_interface_smaller_does_not_cut_parts() {
        let (mut app, ctx, dir) = app("keys");
        fill(&mut app, 2);
        app.select_all();
        let ctrl = Modifiers { ctrl: true, command: true, ..Default::default() };
        press(&mut app, &ctx, ctrl, Key::Minus);
        assert_eq!(app.doc.parts.len(), 2);
        ctx.run_ui(egui::RawInput::default(), |_| {}).textures_delta.clear();
        assert!(ctx.zoom_factor() < 1.0, "the key reaches the interface size");
        press(&mut app, &ctx, Modifiers { shift: true, ..ctrl }, Key::X);
        assert_eq!(app.doc.parts.len(), 1, "cut out has its own key");
        assert!(app.clipboard.is_empty(), "and is not taken for Cut");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn nothing_is_changed_by_keys_while_the_question_is_open() {
        let (mut app, ctx, dir) = three("modal");
        app.guarded(Pending::Quit, &ctx);
        app.select_all();
        press(&mut app, &ctx, Modifiers::NONE, Key::Delete);
        assert_eq!(app.doc.parts.len(), 3);
        press(&mut app, &ctx, Modifiers::NONE, Key::Escape);
        assert!(app.confirm_discard.is_none() && app.any_dirty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_layout_for_moving_parts_gives_way_to_the_step() {
        let (app, ctx, dir) = app("old-layout");
        let mut settings = app.settings.clone();
        assert_eq!(settings.workspaces.len(), 2);
        let mut old = settings.workspaces[0].clone();
        old.name = tr(OLD_WORKSPACE);
        settings.workspaces.push(old);
        settings.workspace = 2;
        let app = App::build(&ctx, false, dir, settings);
        let names: Vec<&str> = app.settings.workspaces.iter().map(|w| w.name.as_str()).collect();
        assert_eq!((names, app.settings.workspace), (vec!["Modelling", "Four views"], 1));
    }

    #[test]
    fn edit_mode_has_hints_of_its_own() {
        let (mut app, _, dir) = app("hints");
        fill(&mut app, 1);
        assert_eq!(crate::ui::hint_key(&app), "tool-select-hint");
        app.enter_edit(app.doc.parts[0].id);
        assert!(crate::ui::hint_key(&app).starts_with("edit-status-"));
        app.set_tool(Tool::Measure);
        assert_eq!(crate::ui::hint_key(&app), "tool-measure-hint");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn hints_say_one_short_thing() {
        for (code, _, text) in crate::i18n::LANGUAGES {
            let texts = crate::i18n::parse(text);
            let tools = TOOLS.iter().map(|t| format!("{}-hint", t.key));
            let others = ["hint-pull", "hint-points", "edit-status-points", "edit-status-edges", "edit-status-faces", "edit-status-lasso", "edit-status-selected"].map(String::from);
            for key in tools.chain(others) {
                let length = texts[key.as_str()].chars().count();
                assert!(length <= 60, "{code}: {key} has {length} letters");
            }
        }
    }

    #[test]
    fn choosing_a_grid_step_changes_what_things_snap_to() {
        let (mut app, _, dir) = app("grid");
        app.settings.snap = false;
        app.set_grid(0.5);
        assert!((app.snap(3.3, false) - 3.5).abs() < 1e-9);
        assert_eq!(app.snap(3.3, true), 3.3, "Ctrl ignores the grid");
        app.set_grid(0.0);
        assert_eq!(app.settings.grid_step, 0.1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_locked_part_cannot_be_picked_selected_or_edited() {
        let (mut app, _, dir) = app("lock");
        fill(&mut app, 2);
        let ids: Vec<Id> = app.doc.parts.iter().map(|p| p.id).collect();
        let colors = crate::mix_grid(&app.skin);
        app.scene.refresh(&app.doc, &app.fonts, &crate::model::DrawOptions { preview: None, paint: None, selection: vec![], hover: None, lit: Vec::new(), focus: None, show_grid: false, show_edges: true, grid_step: 1.0, plate: [256.0; 2], plates: (1, 0.0), check_clashes: false, held: false, apart: 0.0, beside: Default::default(), colors });
        // Both boxes are under a ray straight down.
        let down = |app: &App, locked| app.scene.pick(&app.doc, DVec3::new(2.5, 0.0, 50.0), -DVec3::Z, locked).map(|p| p.0);
        assert!(down(&app, false).is_some());
        app.enter_edit(ids[0]);
        app.set_flag(Flag::Locked, Some(&ids[..1]), true);
        assert!(app.mode == Mode::Object && app.selection.is_empty(), "editing it ends");
        assert_eq!(down(&app, false), Some(ids[1]), "the pointer goes through it");
        app.select_all();
        assert_eq!(app.selection, [ids[1]]);
        app.set_flag(Flag::Locked, None, true);
        assert!(app.all_have(Flag::Locked) && down(&app, false).is_none());
        assert!(down(&app, true).is_some(), "measuring still finds it");
        app.set_flag(Flag::Locked, None, false);
        // Behind a see-through part the solid one is taken.
        app.set_flag(Flag::SeeThrough, Some(&ids[..1]), true);
        assert_eq!(down(&app, false), Some(ids[1]));
        // It is kept in the file, and ordinary parts add nothing to it.
        let text = app.doc.to_json().unwrap();
        assert_eq!(text.matches("see_through").count(), 1);
        assert!(!text.contains("locked"));
        assert_eq!(Document::from_json(&text).unwrap().parts, app.doc.parts);
        app.set_flag(Flag::Hidden, None, true);
        assert!(app.all_have(Flag::Hidden) && app.doc.parts.iter().all(|p| !p.visible));
        let _ = std::fs::remove_dir_all(dir);
    }
}
