//! Scripted pointer input for checking the views without a hand on the
//! mouse: `MECHWRIGHT_PLAY` names a text file, one step a line, played one
//! step a frame. Nothing here runs unless that variable is set.
//!
//!   tool rect | move X Y | down | up | alt on | alt off | shift on | wait N
//!   goto NAME [ACROSS DOWN]   (to a thing by its name, wherever it is now)
//!   turn on | turn off   (play the motion)
//!   log TEXT   (appends TEXT and the state of the drawing to FILE.log)

use std::sync::Mutex;

use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2};

use crate::app::{App, Draft, Tool};

struct Play {
    steps: Vec<String>,
    next: usize,
    wait: u32,
    /// Frames a `goto` has waited for its thing to be drawn.
    patience: u32,
    at: Pos2,
    mods: Modifiers,
    log: std::path::PathBuf,
}

static PLAY: Mutex<Option<Play>> = Mutex::new(None);

pub fn start() {
    let Some(path) = std::env::var_os("MECHWRIGHT_PLAY").map(std::path::PathBuf::from) else { return };
    let Ok(text) = std::fs::read_to_string(&path) else { return };
    let steps = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(str::to_owned).collect();
    let log = path.with_extension("log");
    let _ = std::fs::remove_file(&log);
    *PLAY.lock().unwrap_or_else(|e| e.into_inner()) = Some(Play { steps, next: 0, wait: 0, patience: 0, at: Pos2::ZERO, mods: Modifiers::NONE, log });
}

/// Put the next step of the script into this frame's input.
pub fn feed(app: &mut App, ctx: &egui::Context, raw: &mut egui::RawInput) {
    let mut guard = PLAY.lock().unwrap_or_else(|e| e.into_inner());
    let Some(play) = guard.as_mut() else { return };
    ctx.request_repaint();
    raw.focused = true;
    // The hand on the real mouse and keyboard is busy with something else;
    // what a screen reader asks for is meant for this window.
    raw.events.retain(|e| matches!(e, egui::Event::AccessKitActionRequest(_)));
    if play.wait > 0 {
        play.wait -= 1;
        return;
    }
    let Some(step) = play.steps.get(play.next).cloned() else { return };
    play.next += 1;
    let words: Vec<&str> = step.split_whitespace().collect();
    let on = words.get(1) == Some(&"on");
    match words[0] {
        "tool" => {
            let tool = match words.get(1).copied().unwrap_or("") {
                "rect" => Tool::Rect,
                "circle" => Tool::Circle,
                "polygon" => Tool::Polygon,
                "pen" => Tool::Pen,
                "wall" => Tool::Wall,
                "box" => Tool::Box,
                "sphere" => Tool::Sphere,
                "cylinder" => Tool::Cylinder,
                "ellipsoid" => Tool::Ellipsoid,
                "text" => Tool::Text,
                _ => Tool::Select,
            };
            app.set_tool(tool);
        }
        "move" => {
            let n: Vec<f32> = words[1..].iter().filter_map(|w| w.parse().ok()).collect();
            if n.len() == 2 {
                play.at = Pos2::new(n[0], n[1]);
                raw.events.push(Event::PointerMoved(play.at));
            }
        }
        // Go to a thing by its name, wherever it is now: goto view 0.4 0.6
        // (the view in use, across and down), goto solid, goto start-box
        "goto" => {
            let name = words.get(1).copied().unwrap_or("");
            let n: Vec<f32> = words.iter().skip(2).filter_map(|w| w.parse().ok()).collect();
            let rect = if name == "view" { Some(app.view_rects[app.active_view]) } else { crate::start::spot(ctx, name) };
            if let Some(rect) = rect {
                play.at = rect.min + rect.size() * egui::Vec2::new(n.first().copied().unwrap_or(0.5), n.get(1).copied().unwrap_or(0.5));
                raw.events.push(Event::PointerMoved(play.at));
                play.patience = 0;
            } else if play.patience < 120 {
                // Not drawn yet: the same step again in the next frame.
                play.patience += 1;
                play.next -= 1;
            } else {
                play.patience = 0;
                let _ = std::fs::OpenOptions::new().create(true).append(true).open(&play.log).and_then(|mut f| std::io::Write::write_all(&mut f, format!("goto {name}: not there\n").as_bytes()));
            }
        }
        // Show the question about a new version without asking the net:
        // licence, licence held, licence ended
        "licence" => crate::licence::pretend(app, words.get(1).copied().unwrap_or("")),
        // coffee card, coffee cup
        "coffee" => crate::coffee::pretend(app, words.get(1).copied().unwrap_or("card")),
        // update 1.4.0, or update 1.4.0 page for a release without a program
        "update" => crate::update::pretend(app, words.get(1).copied().unwrap_or("9.9.9"), words.get(2).is_none()),
        // Turn the wheel by so many notches: wheel 2
        "wheel" => {
            let notches = words.get(1).and_then(|w| w.parse().ok()).unwrap_or(1.0);
            raw.events.push(Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: egui::Vec2::new(0.0, notches), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers: play.mods });
        }
        "down" | "up" => raw.events.push(Event::PointerButton { pos: play.at, button: PointerButton::Primary, pressed: words[0] == "down", modifiers: play.mods }),
        "rdown" | "rup" => raw.events.push(Event::PointerButton { pos: play.at, button: PointerButton::Secondary, pressed: words[0] == "rdown", modifiers: play.mods }),
        // Type a move for the edit selection and apply it: typed 0 0 5
        "typed" => {
            let n: Vec<f64> = words[1..].iter().filter_map(|w| w.parse().ok()).collect();
            if n.len() == 3 {
                app.edit.typed_move = [n[0], n[1], n[2]];
                crate::edit::apply(app, crate::edit::Op::Typed);
            }
        }
        // The question about unsaved work: quit, then answer save
        "quit" => app.guarded(crate::app::Pending::Quit, ctx),
        "answer" => app.answer_unsaved(words.get(1) == Some(&"save"), ctx, |_, _| None),
        "print" => crate::print::open(app),
        // A file, as if it had been dropped on the window.
        "open" => app.open_any(words[1..].join(" ").into(), ctx),
        "language" => app.set_language(words.get(1).copied().unwrap_or("en")),
        "theme" => app.set_theme(ctx, words.get(1).copied().unwrap_or("")),
        // Any command by its name: do library-open
        "do" => crate::command::run(app, ctx, words.get(1).copied().unwrap_or("")),
        "library" => {
            if let Some(thing) = words.get(1).and_then(|w| crate::library::THINGS.iter().find(|t| t.key == *w)) {
                crate::library::open(app, thing.key);
            }
        }
        "form" => {
            if let Some(key) = words.get(1).and_then(|w| crate::forms::known(w)) {
                crate::forms::open(app, key);
            }
        }
        // Change a number of the open form: value teeth 20
        "value" => crate::forms::set(app, words.get(1).copied().unwrap_or(""), words.get(2).copied().unwrap_or("")),
        "apply" => crate::forms::apply(app),
        "settings" => crate::settings::open_at(app, words.get(1).copied().unwrap_or("")),
        "sendblender" => app.send_to_blender(),
        // Run a plugin command: plugin 0 1
        "plugin" => {
            let n: Vec<usize> = words[1..].iter().filter_map(|w| w.parse().ok()).collect();
            if n.len() == 2 {
                app.run_plugin(n[0], n[1]);
            }
        }
        "copies" => {
            app.copy_count = words.get(1).and_then(|w| w.parse().ok()).unwrap_or(1);
            app.make_copies();
        }
        "edit" => {
            if let Some(id) = app.doc.parts.last().map(|p| p.id) {
                app.enter_edit(id);
            }
        }
        "kind" => {
            use gp_kernel::edit::ElementKind;
            let kind = match words.get(1).copied().unwrap_or("") {
                "vertex" => ElementKind::Vertex,
                "edge" => ElementKind::Edge,
                _ => ElementKind::Face,
            };
            crate::edit::apply(app, crate::edit::Op::Kind(kind));
        }
        // Pick points, edges or faces by their numbers: elements 3 7
        "elements" => {
            use gp_kernel::edit::{Element, ElementKind};
            let kind = app.edit.kind;
            app.edit.selected = words[1..]
                .iter()
                .filter_map(|w| w.parse().ok())
                .map(|i| match kind {
                    ElementKind::Vertex => Element::Vertex(i),
                    ElementKind::Edge => Element::Edge(i),
                    ElementKind::Face => Element::Face(i),
                })
                .collect();
        }
        // Change a number of Edit shape: shape-set lines 3, shape-set mirror 0
        "shape-set" => {
            let n: f64 = words.get(2).and_then(|w| w.parse().ok()).unwrap_or(0.0);
            match words.get(1).copied().unwrap_or("") {
                "lines" => app.edit.lines = n as u32,
                "steps" => app.edit.steps = n as u32,
                "margin" => app.edit.inset = n,
                "scale" => app.edit.typed_scale = [n, n, 1.0],
                _ => app.edit.mirror = Some(n as usize),
            }
        }
        // A step of Edit shape on what is picked: shape around
        "shape" => {
            use crate::edit::Op;
            let op = match words.get(1).copied().unwrap_or("") {
                "around" => Op::CutAround,
                "inner" => Op::Inner,
                "remove" => Op::Remove,
                "merge" => Op::Merge,
                "bridge" => Op::Bridge,
                _ => Op::Smooth,
            };
            crate::edit::apply(app, op);
        }
        // Put the pointer on a handle of the edit gizmo: gizmo move 0
        "gizmo" => {
            let axis = words.get(2).and_then(|w| w.parse().ok()).unwrap_or(0);
            if let Some(at) = crate::edit::gizmo_point(app, words.get(1).copied().unwrap_or("move"), axis) {
                play.at = at;
                raw.events.push(Event::PointerMoved(at));
            }
        }
        "nudge" => {
            let n: Vec<f32> = words[1..].iter().filter_map(|w| w.parse().ok()).collect();
            if n.len() == 2 {
                play.at += egui::Vec2::new(n[0], n[1]);
                raw.events.push(Event::PointerMoved(play.at));
            }
        }
        "alt" | "shift" | "ctrl" => {
            if words[0] == "alt" {
                play.mods.alt = on;
            } else if words[0] == "ctrl" {
                (play.mods.ctrl, play.mods.command) = (on, on);
            } else {
                play.mods.shift = on;
            }
            raw.events.push(Event::ModifiersChanged(play.mods));
        }
        // A letter that a menu, a list or a shortcut waits for: key Escape
        "key" => {
            if let Some(key) = words.get(1).and_then(|w| egui::Key::from_name(w)) {
                for pressed in [true, false] {
                    raw.events.push(Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: play.mods });
                }
            }
        }
        // Put the pointer on a handle of the selection: handle scale 0. The
        // cubes are 0 to 2, 3 in the middle, and 4 to 6 on the far sides.
        "handle" => {
            let axis = words.get(2).and_then(|w| w.parse().ok()).unwrap_or(0);
            if let Some(at) = crate::viewport::handle_point(app, words.get(1).copied().unwrap_or("move"), axis) {
                play.at = at;
                raw.events.push(Event::PointerMoved(at));
            }
        }
        // Lock or see through the part with this place in the list: lock 1
        "lock" | "through" => {
            let flag = if words[0] == "lock" { crate::app::Flag::Locked } else { crate::app::Flag::SeeThrough };
            if let Some(id) = words.get(1).and_then(|w| w.parse::<usize>().ok()).and_then(|n| app.doc.parts.get(n)).map(|p| p.id) {
                app.set_flag(flag, Some(&[id]), true);
            }
        }
        "select" => app.selection = words[1..].iter().filter_map(|w| w.parse::<usize>().ok()).filter_map(|n| app.doc.parts.get(n)).map(|p| p.id).collect(),
        // Type into the shape being drawn: type 40/2
        "type" => raw.events.extend(words[1..].join(" ").chars().map(|c| Event::Text(c.to_string()))),
        "wait" => play.wait = words.get(1).and_then(|w| w.parse().ok()).unwrap_or(1),
        "turn" => app.playing = on,
        // Begin a lesson, press a button of its card: lesson gears, tutor next
        "lesson" => {
            if let Some(lesson) = words.get(1).and_then(|w| crate::lessons::by_key(w)) {
                crate::tutor::begin(app, lesson);
            }
        }
        "tutor" => crate::tutor::press_named(app, words.get(1).copied().unwrap_or("")),
        // Wait until the lesson has come to a step, at most half a minute.
        "step" => {
            let wanted = words.get(1).and_then(|w| w.parse().ok()).unwrap_or(1);
            if crate::tutor::at_step(app).is_some_and(|n| n < wanted) && play.patience < 1800 {
                play.patience += 1;
                play.next -= 1;
            } else {
                play.patience = 0;
            }
        }
        "log" => {
            let draft = match &app.draft {
                Draft::None => "none".to_string(),
                Draft::Footprint { start, cur } => format!("footprint {start:.1} to {cur:.1}"),
                Draft::Pull { height, wall, .. } => format!("pull height {height:.2} wall {wall:.2}"),
                Draft::Points { pts, .. } => format!("points {}", pts.len()),
            };
            let last = app.doc.parts.last().map_or_else(String::new, |p| format!("{} {:?} {:?} rot {:?} {}", p.name, p.fill, p.transform.pos, p.transform.rot_deg, format!("{:?}", p.shape).chars().take(110).collect::<String>()));
            let size = app.scene.bounds(&app.doc, None).map_or_else(String::new, |(lo, hi)| format!("{:.2} to {:.2}", lo, hi));
            let line = format!("{} | tool {:?} | draft {draft} | parts {} locked {} selected {:?} | alt {} handle {} | edit {} picked, gizmo {} | overlaps {}, joints {:.1?} | print {:?} | bounds {size} | last {last} | {}\n", words[1..].join(" "), app.tool, app.doc.parts.len(), app.doc.parts.iter().filter(|p| p.locked).count(), app.selection, ctx.input(|i| i.modifiers.alt), app.handle_drag.as_ref().map_or_else(|| "none".to_string(), |h| format!("{}{} {:.2}", match h.grip { crate::viewport::Grip::Move => "move", crate::viewport::Grip::Turn => "turn", crate::viewport::Grip::Scale => "scale" }, h.axis, h.value)), app.edit.selected.len(), crate::edit::gizmo_state(app), app.scene.clashes.len(), app.doc.joints.iter().map(|j| j.value).collect::<Vec<_>>(), app.print.verdict(), crate::start::describe(app));
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&play.log) {
                let _ = f.write_all(line.as_bytes());
            }
        }
        _ => {}
    }
}
