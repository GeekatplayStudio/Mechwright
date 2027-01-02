//! Mechwright Studio: simple, exact mechanical design for 3D printing.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod access;
mod apart;
mod app;
mod bambu;
mod beside;
mod camera;
mod changes;
mod command;
mod components;
mod dock;
mod edit;
mod exporting;
mod fit_fields;
mod gear_form;
mod gear_match;
mod fonts;
mod follows;
mod filaments;
mod flow;
mod forms;
mod forms_answers;
mod forms_chain;
mod forms_drawer;
mod forms_photo;
mod forms_pictures;
mod forms_table;
mod i18n;
mod numbers;
mod placing;
mod play;
mod plugins;
mod cables;
mod plugs;
mod print;
mod previews;
mod proven;
mod saving;
mod remake;
mod library;
mod library_pictures;
mod licence;
mod coffee;
mod link;
mod manual;
mod mcp;
mod model;
mod outline;
mod pieces;
mod steps;
mod variables;
mod number;
mod panels;
mod path_edit;
mod path_fields;
mod past;
mod menus;
mod lessons;
mod messages;
mod pen;
mod pie;
mod render;
mod settings;
mod skin;
#[cfg(test)]
mod house_rules;
mod slicers;
mod slicing;
#[cfg(test)]
mod speed;
mod springs;
mod start;
mod running;
mod trials;
mod strength;
mod terminal;
mod desk;
mod together;
mod tutor;
mod tutor_show;
mod stretch;
mod ui;
mod update;
mod typing;
mod viewport;

use std::path::PathBuf;

use eframe::egui;

use app::{App, Pending};
use model::{DrawOptions, ViewColors};

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        play::feed(self, ctx, raw);
        tutor::feed(self, ctx, raw);
        if !typing::busy(self, ctx) {
            typing::keys(self, &mut raw.events);
        }
        access::input(self, ctx, raw);
    }

    /// A minimised window draws nothing, but other programs still get their
    /// answers.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !ctx.input(|i| i.viewport().visible().unwrap_or(true)) {
            self.link(ctx);
            self.end_frame(ctx);
            self.keep_safe();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let skin = self.skin.clone();

        // Closing the window with unsaved work asks first.
        if ctx.input(|i| i.viewport().close_requested()) && self.any_dirty() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            // Once: asking again would undo the ticks.
            if !self.confirm_discard.as_ref().is_some_and(|q| q.then == Pending::Quit) {
                self.guarded(Pending::Quit, &ctx);
            }
        }

        // Esc first puts back a piece that is being dragged, or closes the rest of the options.
        dock::begin(&ctx);
        ui::more_keys(&ctx);
        ui::shortcuts(self, ui);
        self.take_dropped(ui.ctx());
        start::tick(self);
        tutor::tick(self, &ctx);
        variables::tick(self);
        self.link(&ctx);
        self.poll_plugins(&ctx);
        let dt = f64::from(ctx.input(|i| i.stable_dt)).min(0.1);
        self.tick(dt);
        if self.playing || self.apart.moving() {
            ctx.request_repaint();
        }

        // Build what changed before anything draws it.
        let grid = mix_grid(&skin);
        flow::tick(self);
        filaments::tick(self);
        forms::tick(self);
        let piece = pieces::tick(self);
        let options = DrawOptions {
            preview: forms::preview(self).or(piece),
            paint: strength::shown(self).or_else(|| filaments::shown(self)),
            selection: self.selection.clone(),
            hover: self.hover,
            lit: panels::take_lit(self),
            focus: if self.mode == app::Mode::Edit { self.focus } else { None },
            show_grid: self.settings.show_grid,
            show_edges: self.settings.show_edges,
            grid_step: self.settings.grid_step,
            plate: [self.settings.print.size[0], self.settings.print.size[1]],
            plates: print::plates_used(self),
            check_clashes: self.check_clashes,
            held: self.drag.is_some() || self.handle_drag.is_some(),
            apart: self.apart.far,
            beside: self.settings.beside,
            colors: grid,
        };
        self.scene.show_project(self.tab_uid());
        self.scene.refresh(&self.doc, &self.fonts, &options);
        apart::seen(self);
        print::tick(self, &ctx);
        exporting::tick(self, &ctx);
        terminal::tick(self, &ctx);

        let bar = |fill, v: i8| egui::Frame::new().fill(fill).inner_margin(egui::Margin::symmetric(10, v));
        access::area(self, ui, access::Area::Menu);
        egui::Panel::top("menu").frame(bar(skin.panel, 4)).show_separator_line(false).show(ui, |ui| {
            access::called(ui, &i18n::tr("area-menu"));
            menus::bar(self, ui);
        });
        access::area(self, ui, access::Area::Bars(dock::Place::Top));
        dock::bars(self, ui, dock::Place::Top);
        access::area(self, ui, access::Area::Tabs);
        egui::Panel::top("tabs")
            .frame(egui::Frame::new().fill(skin.panel).inner_margin(egui::Margin { left: 8, right: 4, top: 3, bottom: 0 }))
            .exact_size(34.0)
            .show_separator_line(false)
            .show(ui, |ui| {
                access::called(ui, &i18n::tr("area-tabs"));
                ui::tab_strip(self, ui);
            });
        access::area(self, ui, access::Area::Status);
        egui::Panel::bottom("status")
            .frame(bar(skin.panel, 0))
            .exact_size(28.0)
            .show(ui, |ui| {
                access::called(ui, &i18n::tr("area-status"));
                ui::status_bar(self, ui);
            });
        for side in [dock::Place::Bottom, dock::Place::Left, dock::Place::Right] {
            access::area(self, ui, access::Area::Bars(side));
            dock::bars(self, ui, side);
        }
        for side in [dock::Place::Left, dock::Place::Right, dock::Place::Top, dock::Place::Bottom] {
            access::area(self, ui, access::Area::Cards(side));
            dock::cards(self, ui, side);
        }
        access::area(self, ui, access::Area::View);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(skin.background))
            .show(ui, |ui| {
                access::called(ui, &i18n::tr("area-view"));
                start::views(self, ui);
            });

        access::area(self, ui, access::Area::Windows);
        dock::detached(self, ui);
        pie::show(self, ui);
        ui::dialogs(self, ui);
        start::overlay(self, &ctx);
        command::show(self, ui);
        // Say what a drop will do while files hang over the window.
        if ui.ctx().input(|i| !i.raw.hovered_files.is_empty()) {
            let rect = ui.ctx().content_rect();
            let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop-hint")));
            painter.rect_filled(rect, 0.0, skin.veil());
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, i18n::tr("drop-hint"), skin.font(20.0), skin.text);
        }
        exporting::show(self, ui);
        outline::show(self, ui);
        steps::show(self, ui);
        coffee::show(self, &ctx);
        variables::show(self, ui);
        library::dialogs(self, ui);
        settings::show(self, ui);
        self.settings.zoom = ctx.zoom_factor();
        ui::toasts(self, ui);
        tutor_show::show(self, ui);
        access::end(self, &ctx);
        self.end_frame(&ctx);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.skin.background.to_normalized_gamma_f32()
    }
}

/// Viewport line colours derived from the theme, as Meshwright draws them.
fn mix_grid(skin: &skin::Skin) -> ViewColors {
    ViewColors {
        grid: skin::mix(skin.background, skin.text, 0.07),
        grid_major: skin::mix(skin.background, skin.text, 0.16),
        edge: skin::mix(skin.background, skin.text, if skin.dark { 0.08 } else { 0.75 }),
        beside: skin::mix(skin.background, skin.text, 0.5),
        selected: skin.accent_2,
        hover: skin.text,
        clash: skin.danger,
        axis_x: skin::mix(skin.background, skin.axes()[0], 0.7),
        axis_y: skin::mix(skin.background, skin.axes()[1], 0.7),
    }
}

/// Write what went wrong where the user (and we) can find it. The recovery
/// copy of the document is saved continuously, so no work is lost.
fn install_crash_log() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let dir = app::data_dir();
        let _ = std::fs::create_dir_all(&dir);
        let trace = std::backtrace::Backtrace::force_capture();
        let text = format!("Mechwright Studio {}\n{info}\n\n{trace}\n", env!("CARGO_PKG_VERSION"));
        let _ = std::fs::write(dir.join("crash.log"), text);
        default(info);
    }));
}

const HELP: &str = "Mechwright Studio

Usage:
  mechwright [FILE.gpb]            Open the window, optionally with a project
  mechwright --mcp [FILE.gpb]      Run as an MCP server on stdin/stdout (no window);
                                `mechwright mcp` does the same
  mechwright --call TOOL [JSON] [--project FILE.gpb] [--save]
                                Run one API tool and print its JSON result
  mechwright --call TOOL [JSON] --window
                                The same in the project that is open in the
                                window; each change is one step of Undo there
  mechwright --run SCRIPT.mws [--project FILE.gpb] [--out FILE.gpb]
                                Run a build script, on an empty project or on
                                FILE.gpb, and save the result to --out (or back
                                to --project)
  mechwright --slicers             List the slicers found on this computer
  mechwright --bambu OUT.3mf --project FILE.gpb
                                Write a project for Bambu Studio: your printer
                                and settings from Bambu Studio, each part on a
                                filament of its material and colour
  mechwright --for SLICER OUT.3mf --project FILE.gpb [--program EXE]
                                The same for bambu, creality, orca or prusa;
                                --program where it is not in its usual place
  mechwright --tools               Print every tool with its JSON schema
  mechwright --api-docs            Print the API reference as Markdown
  mechwright --licence [KEY]       Show the licence, or add a commercial one
  mechwright --licence remove      Take the licence off this computer
  mechwright --version             Print the version
";

fn session(project: Option<&str>) -> Result<gp_kernel::api::Session, String> {
    let fonts = fonts::SystemFonts::scan();
    let names = fonts.names().map(str::to_owned).collect();
    let mut session = gp_kernel::api::Session::new(Box::new(fonts), names);
    licence::load();
    // Kinds of fit mean the gaps of the printer set in the window.
    let printer = app::load_settings().print;
    session.printer = printer.conditions();
    // So do the values that were measured on test prints.
    gp_kernel::materials::set_measured(&printer.measured);
    if let Some(path) = project {
        let path = std::path::absolute(path).map_err(|e| e.to_string())?;
        session.call("open_project", &serde_json::json!({ "path": path })).map_err(|e| e.to_string())?;
    }
    Ok(session)
}

/// Commands that run without a window. `None` means: open the window.
fn command_line(args: &[String]) -> Option<Result<(), String>> {
    let after = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).map(String::as_str);
    Some(match args.first().map(String::as_str)? {
        "--version" | "-V" => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        "--help" | "-h" => {
            print!("{HELP}");
            Ok(())
        }
        "--licence" | "--license" => licence::command(args.get(1).map(String::as_str)),
        "--api-docs" => {
            print!("{}", mcp::api_markdown());
            Ok(())
        }
        "--slicers" => {
            let list: Vec<_> = slicers::installed().iter().map(|s| serde_json::json!({"name": s.name, "program": s.exe, "full_project": s.project.map(slicing::Kind::id)})).collect();
            println!("{}", serde_json::to_string_pretty(&list).unwrap_or_default());
            Ok(())
        }
        "--tools" => {
            let list: Vec<_> = gp_kernel::api::tools()
                .iter()
                .chain(mcp::link_tools().iter())
                .map(|t| serde_json::json!({"name": t.name, "description": t.description, "inputSchema": t.input_schema, "readOnly": t.read_only}))
                .collect();
            println!("{}", serde_json::to_string_pretty(&list).unwrap_or_default());
            Ok(())
        }
        "--mcp" | "mcp" => session(args.get(1).map(String::as_str)).and_then(|s| mcp::serve(s).map_err(|e| e.to_string())),
        "--call" => (|| {
            let tool = args.get(1).ok_or("--call needs a tool name; see --tools")?;
            let json = args.get(2).filter(|a| !a.starts_with("--")).map_or("{}", String::as_str);
            let arguments: serde_json::Value = serde_json::from_str(json).map_err(|e| format!("the arguments are not valid JSON: {e}"))?;
            let mut s = desk::Desk::new(session(after("--project"))?);
            s.name = "mechwright --call".into();
            if args.iter().any(|a| a == "--window") {
                if after("--project").is_some() {
                    return Err("--window works in the project that is open; leave out --project".into());
                }
                s.sit(false)?;
            }
            let value = s.call(tool, &arguments)?;
            if args.iter().any(|a| a == "--save") {
                s.call("save_project", &serde_json::json!({})).map_err(|e| e.to_string())?;
            }
            println!("{}", serde_json::to_string_pretty(&value).unwrap_or_default());
            Ok(())
        })(),
        option @ ("--bambu" | "--for") => (|| {
            let named = option == "--for";
            let kind = if named { args.get(1).and_then(|id| slicing::Kind::by_id(id)).ok_or("--for needs a slicer: bambu, creality, orca or prusa")? } else { slicing::Kind::Bambu };
            let out = args.get(1 + usize::from(named)).filter(|a| !a.starts_with("--")).ok_or_else(|| format!("{option} needs the file to write"))?;
            let out = std::path::absolute(out).map_err(|e| e.to_string())?;
            let exe = match after("--program") {
                Some(exe) => std::path::PathBuf::from(exe),
                None => slicers::installed().into_iter().find(|s| s.project == Some(kind)).map(|s| s.exe).ok_or_else(|| format!("{} was not found on this computer", kind.program()))?,
            };
            let s = session(Some(after("--project").ok_or_else(|| format!("{option} needs --project FILE.gpb"))?))?;
            let (meshes, finishes) = s.print_parts().map_err(|e| e.to_string())?;
            let refs: Vec<(String, &gp_kernel::TriMesh)> = meshes.iter().map(|(n, m)| (n.clone(), m)).collect();
            let written = kind.write(&exe, &slicing::Job { parts: &refs, finishes: &finishes, plates: s.doc.laid_on().as_ref() }, &out)?;
            println!("{}", serde_json::json!({"path": out, "printer": written.printer, "process": written.process, "filaments": written.filaments, "no_room_for_tower": written.crowded.iter().map(|p| p + 1).collect::<Vec<_>>()}));
            Ok(())
        })(),
        "--run" => (|| {
            let file = args.get(1).filter(|a| !a.starts_with("--")).ok_or("--run needs a script file")?;
            let script = std::path::absolute(file).map_err(|e| e.to_string())?;
            let mut s = session(after("--project"))?;
            let value = s.call("run_script", &serde_json::json!({ "path": script })).map_err(|e| e.to_string())?;
            if let Some(out) = after("--out") {
                let out = std::path::absolute(out).map_err(|e| e.to_string())?;
                s.call("save_project", &serde_json::json!({ "path": out })).map_err(|e| e.to_string())?;
            } else if after("--project").is_some() {
                s.call("save_project", &serde_json::json!({})).map_err(|e| e.to_string())?;
            }
            let mut value = value;
            // A picture is megabytes of text; it is no use on a terminal.
            if let Some(last) = value.get_mut("last_result").and_then(|v| v.as_object_mut()) {
                last.remove("image_png_base64");
            }
            println!("{}", serde_json::to_string_pretty(&value).unwrap_or_default());
            Ok(())
        })(),
        flag if flag.starts_with("--") => Err(format!("unknown option {flag}\n\n{HELP}")),
        _ => return None,
    })
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(outcome) = command_line(&args) {
        if let Err(message) = outcome {
            eprintln!("{message}");
            std::process::exit(1);
        }
        return Ok(());
    }
    install_crash_log();
    terminal::listen();
    play::start();
    let open = std::env::args_os().nth(1).map(PathBuf::from).map(|p| std::path::absolute(&p).unwrap_or(p));
    let mut viewport = egui::ViewportBuilder::default()
        // Played from a script, the window leaves the keyboard where it is.
        .with_active(std::env::var_os("MECHWRIGHT_PLAY").is_none())
        .with_title("Mechwright Studio")
        .with_app_id("mechwright")
        .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon/mechwright.png")).unwrap_or_default())
        .with_drag_and_drop(true)
        .with_inner_size([1440.0, 900.0])
        .with_min_inner_size([960.0, 600.0]);
    // Put the window back where it was, unless that is somewhere odd (a
    // screen that has since been unplugged tends to give far-off values).
    if let Some(w) = app::load_settings().window {
        let sane = w.size[0] >= 600.0 && w.size[1] >= 400.0 && w.size[0] <= 16000.0 && w.pos[0] > -200.0 && w.pos[1] > -100.0 && w.pos[0] < 12000.0 && w.pos[1] < 8000.0;
        if sane {
            viewport = viewport.with_inner_size(w.size).with_position(w.pos).with_maximized(w.maximized);
        }
    }
    let options = eframe::NativeOptions { viewport, renderer: eframe::Renderer::Wgpu, ..Default::default() };
    let ended = eframe::run_native("Mechwright Studio", options, Box::new(|cc| Ok(Box::new(App::new(cc, open)))));
    past::finish();
    saving::finish(&app::data_dir());
    ended
}
