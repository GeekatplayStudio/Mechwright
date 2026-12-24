//! Application state and every command the interface can trigger. Views only
//! call methods here; nothing in the interface edits files directly.

use std::path::{Path, PathBuf};

use eframe::egui;
use gp_kernel::gears::{GearKind, GearSpec};
use gp_kernel::glam::DVec3;
use gp_kernel::mesh::BoolOp;
use gp_kernel::profile::Profile;
use gp_kernel::scene::{Document, Id, JointKind};
use gp_kernel::shape::{Fill, Shape, Transform};
use gp_kernel::{TriMesh, export};
use serde::{Deserialize, Serialize};

use crate::camera::{Camera, ViewKind};
use crate::fonts::SystemFonts;
use crate::i18n::{self, tr, trf};
use crate::model::Scene;
use crate::skin::Skin;

pub const FILE_EXT: &str = "gpb";
const UNDO_LIMIT: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Select,
    Rect,
    Circle,
    Polygon,
    Wall,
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
    ToolInfo { tool: Tool::Measure, icon: icon::RULER, key: "tool-measure", shortcut: Some(Key::M), group: 0 },
    ToolInfo { tool: Tool::Wall, icon: icon::LINE_SEGMENTS, key: "tool-wall", shortcut: Some(Key::L), group: 1 },
    ToolInfo { tool: Tool::Rect, icon: icon::RECTANGLE, key: "tool-rect", shortcut: Some(Key::R), group: 1 },
    ToolInfo { tool: Tool::Circle, icon: icon::CIRCLE, key: "tool-circle", shortcut: Some(Key::C), group: 1 },
    ToolInfo { tool: Tool::Polygon, icon: icon::POLYGON, key: "tool-polygon", shortcut: Some(Key::P), group: 1 },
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
    /// Clicking the corners of a polygon or wall.
    Points { pts: Vec<DVec3>, cur: DVec3 },
    /// The outline is done; moving the pointer sets the height.
    Pull {
        profile: Profile,
        origin: DVec3,
        height: f64,
        wall: f64,
        anchor: egui::Pos2,
        /// The user typed a value, so the pointer no longer changes it.
        height_locked: bool,
    },
}

pub struct MoveDrag {
    pub start: DVec3,
    pub originals: Vec<(Id, [f64; 3])>,
    pub joint_origins: Vec<(Id, [f64; 3])>,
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
    pub four_views: bool,
    pub float_parts: bool,
    pub float_properties: bool,
    pub float_motion: bool,
    pub show_right_panel: bool,
    /// Let other programs ask this window to open a project.
    pub accept_files: bool,
    /// Where Meshwright is, when it is not in a usual place.
    pub meshwright_exe: String,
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
            four_views: false,
            float_parts: false,
            float_properties: false,
            float_motion: false,
            show_right_panel: true,
            accept_files: true,
            meshwright_exe: String::new(),
            params: Params::default(),
        }
    }
}

pub struct GearDialog {
    pub spec: GearSpec,
    pub mate_teeth: u32,
    pub pair: bool,
}

pub struct App {
    pub doc: Document,
    committed: Document,
    undo: Vec<Document>,
    redo: Vec<Document>,
    pub path: Option<PathBuf>,
    pub dirty: bool,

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
    pub draft: Draft,
    pub drag: Option<MoveDrag>,
    pub measure: Vec<DVec3>,
    pub cursor: Option<DVec3>,

    pub views: [Camera; 4],
    pub active_view: usize,
    /// Where each view was drawn last frame, for commands given by key.
    pub view_rects: [egui::Rect; 4],

    pub playing: bool,
    pub play_joint: Option<Id>,
    pub play_speed: f64,
    pub check_clashes: bool,

    pub toasts: Vec<Toast>,
    pub gear_dialog: Option<GearDialog>,
    pub show_about: bool,
    pub show_shortcuts: bool,
    pub confirm_discard: Option<Pending>,
    inbox: Option<crate::link::Inbox>,
    wake: egui::Context,
    last_autosave: f64,
    autosave_due: bool,
}

/// What to do once the user has agreed to lose unsaved changes.
#[derive(Clone, PartialEq)]
pub enum Pending {
    New,
    Open,
    /// A file named by another program or the command line.
    OpenFile(PathBuf),
    Quit,
}

pub fn data_dir() -> PathBuf {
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

fn recovery_path(dir: &Path) -> PathBuf {
    dir.join(format!("recovery.{FILE_EXT}"))
}

/// Same document apart from where the joints currently stand, so that
/// playing a motion does not flood the undo history.
fn same_design(a: &Document, b: &Document) -> bool {
    a.parts == b.parts
        && a.links == b.links
        && a.joints.len() == b.joints.len()
        && a.joints.iter().zip(&b.joints).all(|(x, y)| {
            let mut y = y.clone();
            y.value = x.value;
            *x == y
        })
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, open: Option<PathBuf>) -> Self {
        let data_dir = data_dir();
        let _ = std::fs::create_dir_all(&data_dir);
        let mut settings: Settings = std::fs::read_to_string(data_dir.join("settings.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        if settings.language.is_empty() {
            settings.language = i18n::system_language().into();
        }
        i18n::set_language(&settings.language);
        let (themes, _) = gp_theme::load_all(&data_dir.join("skins"));
        let theme = themes.iter().find(|t| t.id == settings.theme).or(themes.first());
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
        crate::fonts::install(&cc.egui_ctx);
        skin.apply(&cc.egui_ctx, true);
        let fonts = SystemFonts::scan();
        if settings.params.font.is_empty() || !fonts.names().any(|n| n == settings.params.font) {
            settings.params.font = fonts.default_name();
        }
        let mut app = Self {
            doc: Document::default(),
            committed: Document::default(),
            undo: Vec::new(),
            redo: Vec::new(),
            path: None,
            dirty: false,
            scene: Scene::default(),
            fonts,
            skin,
            themes,
            saved_settings: settings.clone(),
            settings,
            gpu_ok: crate::render::install(cc),
            selection: Vec::new(),
            hover: None,
            tool: Tool::Select,
            draft: Draft::None,
            drag: None,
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
            check_clashes: true,
            toasts: Vec::new(),
            gear_dialog: None,
            show_about: false,
            show_shortcuts: false,
            confirm_discard: None,
            inbox: None,
            wake: cc.egui_ctx.clone(),
            last_autosave: 0.0,
            autosave_due: false,
            data_dir,
        };
        let recovery = recovery_path(&app.data_dir);
        if let Some(path) = open {
            app.load(&path);
        } else if let Ok(text) = std::fs::read_to_string(&recovery) {
            // The last session did not end cleanly: bring its work back.
            if let Ok(doc) = Document::from_json(&text) {
                if !doc.parts.is_empty() {
                    app.doc = doc.clone();
                    app.committed = doc;
                    app.dirty = true;
                    app.toast(tr("toast-recovered"), ToastKind::Good);
                }
            }
        }
        app
    }

    pub fn toast(&mut self, text: impl Into<String>, kind: ToastKind) {
        // `until` is filled in when first shown, where the clock is known.
        self.toasts.push(Toast { text: text.into(), kind, until: 0.0 });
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
    }

    pub fn set_tool(&mut self, tool: Tool) {
        self.tool = tool;
        self.draft = Draft::None;
        self.drag = None;
        self.measure.clear();
    }

    // ---- history -------------------------------------------------------

    /// Called once per frame: when an edit has settled, record it for undo
    /// and save a recovery copy.
    pub fn end_frame(&mut self, ctx: &egui::Context) {
        let busy = ctx.input(|i| i.pointer.any_down()) || self.drag.is_some();
        if !busy && !same_design(&self.doc, &self.committed) {
            self.undo.push(std::mem::replace(&mut self.committed, self.doc.clone()));
            if self.undo.len() > UNDO_LIMIT {
                self.undo.remove(0);
            }
            self.redo.clear();
            self.dirty = true;
            self.autosave_due = true;
        }
        let now = ctx.input(|i| i.time);
        if self.autosave_due && now - self.last_autosave > 2.0 {
            self.autosave_due = false;
            self.last_autosave = now;
            if let Ok(json) = self.doc.to_json() {
                let _ = export::write_atomic(&recovery_path(&self.data_dir), json.as_bytes());
            }
        }
        if self.settings != self.saved_settings {
            self.saved_settings = self.settings.clone();
            if let Ok(json) = serde_json::to_string_pretty(&self.settings) {
                let _ = export::write_atomic(&self.data_dir.join("settings.json"), json.as_bytes());
            }
        }
        self.selection.retain(|id| self.doc.part(*id).is_some());
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(self.title()));
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) {
        if let Some(prev) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.committed, prev.clone()));
            self.doc = prev;
            self.dirty = true;
            self.autosave_due = true;
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.committed, next.clone()));
            self.doc = next;
            self.dirty = true;
            self.autosave_due = true;
        }
    }

    // ---- files ---------------------------------------------------------

    fn reset(&mut self, doc: Document, path: Option<PathBuf>) {
        self.doc = doc.clone();
        self.committed = doc;
        self.undo.clear();
        self.redo.clear();
        self.path = path;
        self.dirty = false;
        self.selection.clear();
        self.draft = Draft::None;
        self.playing = false;
        let _ = std::fs::remove_file(recovery_path(&self.data_dir));
    }

    /// Run `action` now, or ask first when there are unsaved changes.
    pub fn guarded(&mut self, action: Pending, ctx: &egui::Context) {
        if self.dirty {
            self.confirm_discard = Some(action);
        } else {
            self.run_pending(action, ctx);
        }
    }

    pub fn run_pending(&mut self, action: Pending, ctx: &egui::Context) {
        match action {
            Pending::New => self.reset(Document::default(), None),
            Pending::Open => {
                let picked = rfd::FileDialog::new().add_filter(tr("file-filter"), &[FILE_EXT]).pick_file();
                if let Some(path) = picked {
                    self.load(&path);
                }
            }
            Pending::OpenFile(path) => self.load(&path),
            Pending::Quit => {
                self.dirty = false;
                let _ = std::fs::remove_file(recovery_path(&self.data_dir));
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    pub fn load(&mut self, path: &Path) {
        let loaded = std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|s| Document::from_json(&s).map_err(|e| e.to_string()));
        match loaded {
            Ok(doc) => {
                self.reset(doc, Some(path.to_owned()));
                self.zoom_fit();
            }
            Err(e) => self.fail(trf("toast-open-failed", &[&e])),
        }
    }

    pub fn save(&mut self, save_as: bool) -> bool {
        let path = match (&self.path, save_as) {
            (Some(p), false) => Some(p.clone()),
            _ => rfd::FileDialog::new()
                .add_filter(tr("file-filter"), &[FILE_EXT])
                .set_file_name(format!("{}.{FILE_EXT}", tr("untitled")))
                .save_file(),
        };
        let Some(path) = path else { return false };
        match self.doc.to_json().and_then(|j| export::write_atomic(&path, j.as_bytes())) {
            Ok(()) => {
                self.path = Some(path);
                self.dirty = false;
                let _ = std::fs::remove_file(recovery_path(&self.data_dir));
                self.toast(tr("toast-saved"), ToastKind::Good);
                true
            }
            Err(e) => {
                self.fail(trf("toast-save-failed", &[&e]));
                false
            }
        }
    }

    /// The selection, or everything visible when nothing is selected, as
    /// meshes in world space, and the names of parts that are not printable.
    fn export_meshes(&self) -> (Vec<(String, TriMesh)>, Vec<String>) {
        let ids: Vec<Id> = if self.selection.is_empty() {
            self.doc.parts.iter().filter(|p| p.visible).map(|p| p.id).collect()
        } else {
            self.selection.clone()
        };
        let mut meshes: Vec<(String, TriMesh)> = Vec::new();
        let mut broken = Vec::new();
        for id in ids {
            let (Some(part), Some(built)) = (self.doc.part(id), self.scene.built(id)) else { continue };
            let Ok(solid) = &built.solid else {
                broken.push(part.name.clone());
                continue;
            };
            let mesh = solid.transformed(&self.doc.pose(part)).mesh();
            if !mesh.report().is_printable() {
                broken.push(part.name.clone());
            }
            meshes.push((part.name.clone(), mesh));
        }
        (meshes, broken)
    }

    pub fn export(&mut self, stl: bool) {
        let (meshes, broken) = self.export_meshes();
        if meshes.is_empty() {
            self.toast(tr("toast-nothing-to-export"), ToastKind::Info);
            return;
        }
        let (ext, name) = if stl { ("stl", "STL") } else { ("3mf", "3MF") };
        let stem = self.path.as_ref().and_then(|p| p.file_stem()).map_or_else(|| tr("untitled"), |s| s.to_string_lossy().into_owned());
        let Some(path) = rfd::FileDialog::new().add_filter(name, &[ext]).set_file_name(format!("{stem}.{ext}")).save_file() else {
            return;
        };
        let refs: Vec<(String, &TriMesh)> = meshes.iter().map(|(n, m)| (n.clone(), m)).collect();
        match export::export(&path, &refs) {
            Ok(()) if broken.is_empty() => {
                let tris: usize = meshes.iter().map(|m| m.1.tris.len()).sum();
                self.toast(trf("toast-exported", &[&meshes.len(), &tris]), ToastKind::Good);
            }
            Ok(()) => self.toast(trf("toast-exported-with-problems", &[&broken.join(", ")]), ToastKind::Bad),
            Err(e) => self.fail(trf("toast-save-failed", &[&e])),
        }
    }

    // ---- other apps ----------------------------------------------------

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
            }
        }
        if let Some(path) = self.inbox.as_ref().and_then(crate::link::Inbox::poll) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            self.guarded(Pending::OpenFile(path), ctx);
        }
    }

    /// Write the design as 3MF and hand it to Meshwright for checking.
    pub fn send_to_meshwright(&mut self) {
        use crate::link::{MeshwrightError, Sent};
        let (meshes, _) = self.export_meshes();
        if meshes.is_empty() {
            self.toast(tr("toast-nothing-to-export"), ToastKind::Info);
            return;
        }
        let stem = self.path.as_ref().and_then(|p| p.file_stem()).map_or_else(|| tr("untitled"), |s| s.to_string_lossy().into_owned());
        let dir = self.data_dir.join("handoff");
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join(format!("{stem}.3mf"));
        let refs: Vec<(String, &TriMesh)> = meshes.iter().map(|(n, m)| (n.clone(), m)).collect();
        if let Err(e) = export::export(&file, &refs) {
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
            Tool::Text => Shape::Text { text: p.text.clone(), font: p.font.clone(), size: p.text_size, height: p.text_height },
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

    /// Finish the shape being drawn.
    pub fn commit_draft(&mut self) {
        let Draft::Pull { profile, origin, height, wall, .. } = std::mem::replace(&mut self.draft, Draft::None) else {
            return;
        };
        let is_wall = matches!(profile, Profile::Path { .. });
        let shape = Shape::Extrude {
            profile,
            height: height.max(0.01),
            top_scale: 1.0,
            twist_deg: 0.0,
            segments: self.settings.params.segments,
        };
        let fill = if wall > 0.0 && !is_wall {
            Fill::Shell { wall, open_top: self.settings.params.open_top, infill: self.settings.params.infill / 100.0 }
        } else {
            Fill::Solid
        };
        let id = self.doc.add(shape, fill, Transform::at(origin.to_array()));
        self.settings.params.height = height;
        self.selection = vec![id];
    }

    pub fn delete_selection(&mut self) {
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

    pub fn select_all(&mut self) {
        self.selection = self.doc.parts.iter().filter(|p| p.visible).map(|p| p.id).collect();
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
        let joint = self.doc.add_joint(id, kind, origin, [0.0, 0.0, 1.0]);
        self.play_joint = Some(joint);
        self.settings.show_right_panel = true;
    }

    pub fn add_gear(&mut self) {
        let Some(dialog) = self.gear_dialog.take() else { return };
        let at = [0.0, 0.0, 0.0];
        if dialog.pair {
            let mut mate = dialog.spec.clone();
            mate.teeth = dialog.mate_teeth;
            // Parallel helical gears must lean opposite ways to mesh.
            mate.kind = match mate.kind {
                GearKind::Helical { helix_deg } => GearKind::Helical { helix_deg: -helix_deg },
                GearKind::Herringbone { helix_deg } => GearKind::Herringbone { helix_deg: -helix_deg },
                k => k,
            };
            match self.doc.add_gear_pair(dialog.spec.clone(), mate, at) {
                Ok((joint, parts)) => {
                    self.selection = parts.to_vec();
                    self.play_joint = Some(joint);
                    self.toast(tr("toast-gears-added"), ToastKind::Good);
                }
                Err(e) => {
                    self.fail(e);
                    self.gear_dialog = Some(dialog);
                    return;
                }
            }
        } else {
            let id = self.doc.add(Shape::Gear(dialog.spec.clone()), Fill::Solid, Transform::at(at));
            self.selection = vec![id];
        }
        self.zoom_fit();
    }

    pub fn zoom_fit(&mut self) {
        // Solids are built during the frame; frame what exists so far.
        let ids = (!self.selection.is_empty()).then_some(self.selection.as_slice());
        let bounds = self.scene.bounds(&self.doc, ids).or_else(|| self.scene.bounds(&self.doc, None));
        let (lo, hi) = bounds.unwrap_or((DVec3::new(-60.0, -60.0, 0.0), DVec3::new(60.0, 60.0, 40.0)));
        for v in &mut self.views {
            v.fit(lo, hi);
        }
    }

    /// Advance a playing motion by `dt` seconds.
    pub fn tick(&mut self, dt: f64) {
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
            value = value.rem_euclid(360.0);
        }
        self.doc.drive(joint.id, value);
    }
}
