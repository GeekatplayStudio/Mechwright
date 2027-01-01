//! What an assistant works on: a project of its own, or the one that is
//! open in the window. The other side of this is [`crate::together`].

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gp_kernel::scene::Document;
use gp_kernel::api::{Aside, Session};
use serde_json::{Value, json};

use crate::link::{self, LiveError, Window};

/// How often a change is worked out again when the user was faster.
const TRIES: usize = 4;
/// How long a window that was started may take until it listens.
const START_WAIT: Duration = Duration::from_secs(20);

const CLOSED: &str = "The window was closed. What was done there stayed with the user. You are back in your own project; call work_in_window to begin again.";

/// A place in the open window.
struct Seat {
    window: Window,
    seat: String,
    /// The number of the state this side knows.
    state: Option<u64>,
}

impl Seat {
    fn ask(&self, what: &str, mut more: Value) -> Result<Value, LiveError> {
        more["do"] = json!(what);
        more["seat"] = json!(self.seat);
        self.window.ask(&more)
    }
}

pub struct Desk {
    pub session: Session,
    /// The assistant's own project, while it works in the window.
    own: Option<Aside>,
    seat: Option<Seat>,
    /// What the program calls itself.
    pub name: String,
    /// Where the window leaves word of itself.
    apps: PathBuf,
}

impl Desk {
    pub fn new(session: Session) -> Desk {
        Desk::at(session, &link::apps_dir())
    }

    fn at(session: Session, apps: &Path) -> Desk {
        Desk { session, own: None, seat: None, name: String::new(), apps: apps.to_owned() }
    }

    /// Run any tool, on whatever is being worked on.
    pub fn call(&mut self, tool: &str, args: &Value) -> Result<Value, String> {
        match tool {
            "work_in_window" => {
                if args.get("on").and_then(Value::as_bool).unwrap_or(true) {
                    self.sit(true)
                } else {
                    let was = self.seat.is_some();
                    self.stand();
                    Ok(json!({"working_in": "own_project", "was_in_window": was, "parts": self.session.doc.parts.len()}))
                }
            }
            "selection_in_window" => {
                if self.seat.is_none() {
                    return Err("Call work_in_window first: this is about the project that is open in the window.".into());
                }
                let mut said = self.ask("select", json!({"ids": args.get("ids")}))?;
                Ok(json!({"selected": said["selected"].take()}))
            }
            _ if self.seat.is_none() => crate::mcp::call(&mut self.session, tool, args),
            "open_project" | "new_project" => Err("You are working in the project that is open in the window, and which one that is, is up to the user. To work on another one, call work_in_window with `on` false first.".into()),
            "save_script" => Err("A build script needs every step, and what the user did in the window is not among yours. Use export_blender_script, or save_project.".into()),
            "show_in_window" => Ok(json!({"shown_in": "open_window", "note": "You are working in the window: the user sees every change already."})),
            "save_project" => {
                let said = self.ask("save", json!({"path": args.get("path")}))?;
                self.session.path = said["path"].as_str().map(PathBuf::from);
                Ok(json!({"path": said["path"]}))
            }
            _ => self.change(tool, args),
        }
    }

    fn change(&mut self, tool: &str, args: &Value) -> Result<Value, String> {
        for _ in 0..TRIES {
            self.fetch()?;
            let before = self.session.doc.clone();
            let out = crate::mcp::call(&mut self.session, tool, args)?;
            if self.session.doc == before {
                return Ok(out);
            }
            let state = self.seat.as_ref().and_then(|s| s.state);
            let said = self.ask("change", json!({"state": state, "tool": tool, "document": self.session.doc}));
            match said {
                Ok(said) if said["stale"] == true => {
                    // The user was faster. Nothing was changed; once more
                    // with what is there now.
                    self.forget();
                }
                Ok(said) => {
                    if let Some(seat) = &mut self.seat {
                        seat.state = said["state"].as_u64();
                    }
                    return Ok(out);
                }
                Err(e) => {
                    self.forget();
                    return Err(e);
                }
            }
        }
        Err("The user keeps changing the project in the window, so this was not done. Try again in a moment.".into())
    }

    /// The next look at the window takes the whole project, whatever the
    /// state's number is.
    fn forget(&mut self) {
        if let Some(seat) = &mut self.seat {
            seat.state = None;
        }
    }

    /// The project as it stands in the window.
    fn fetch(&mut self) -> Result<(), String> {
        let known = self.seat.as_ref().and_then(|s| s.state);
        let mut said = self.ask("project", json!({"state": known}))?;
        let state = said["state"].as_u64();
        let path = said["path"].as_str().map(PathBuf::from);
        if said["same"] == true {
            self.session.path = path;
            return Ok(());
        }
        let doc: Document = Document::from_json(&said["document"].take().to_string()).map_err(|e| e.to_string())?;
        if known.is_some() && known == state {
            // Only a joint moved: the steps taken so far still hold.
            (self.session.doc, self.session.path) = (doc, path);
        } else {
            self.session.take_over(doc, path);
        }
        if let Some(seat) = &mut self.seat {
            seat.state = state;
        }
        Ok(())
    }

    fn ask(&mut self, what: &str, more: Value) -> Result<Value, String> {
        let Some(seat) = &self.seat else { return Err(CLOSED.into()) };
        seat.ask(what, more).map_err(|e| match e {
            LiveError::Said(why) => why,
            LiveError::Gone => {
                self.stand();
                CLOSED.to_owned()
            }
        })
    }

    /// Begin to work in the open window. With `start`, one is opened when
    /// there is none.
    pub fn sit(&mut self, start: bool) -> Result<Value, String> {
        let window = match Window::open(&self.apps) {
            Some(window) => window,
            None if start => {
                link::start_window()?;
                let begun = Instant::now();
                loop {
                    std::thread::sleep(Duration::from_millis(250));
                    if let Some(window) = Window::open(&self.apps) {
                        break window;
                    }
                    if begun.elapsed() > START_WAIT {
                        return Err("Mechwright Studio was started, but its window does not answer. Perhaps the user has switched off \"Accept files from other apps\" in Settings, Other apps.".into());
                    }
                }
            }
            None => return Err("No Mechwright Studio window is open, or it does not accept requests from other programs (Settings, Other apps).".into()),
        };
        let seat = Seat { window, seat: link::seat().ok_or("the computer gave no random numbers")?, state: None };
        let said = seat.ask("join", json!({"name": self.name})).map_err(|e| match e {
            LiveError::Said(why) => why,
            LiveError::Gone => CLOSED.to_owned(),
        })?;
        self.seat = Some(seat);
        if self.own.is_none() {
            self.own = Some(self.session.set_aside());
        }
        self.fetch()?;
        Ok(json!({
            "working_in": "open_window",
            "project": said["project"],
            "path": said["path"],
            "unsaved": said["unsaved"],
            "parts": self.session.doc.parts.len(),
            "selected": said["selected"],
        }))
    }

    /// Go back to the assistant's own project.
    fn stand(&mut self) {
        if let Some(seat) = self.seat.take() {
            let _ = seat.ask("leave", json!({}));
        }
        if let Some(own) = self.own.take() {
            self.session.take_up(own);
        }
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        self.stand();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use gp_kernel::text::NoFonts;

    /// A window that listens, and an assistant that finds it. The window
    /// runs here, the assistant on a thread of its own, as in life.
    struct Room {
        app: App,
        ctx: eframe::egui::Context,
        apps: PathBuf,
    }

    fn room(name: &str) -> Room {
        let (mut app, ctx) = crate::command::tests::app(name);
        let apps = std::env::temp_dir().join(format!("gp-desk-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&apps);
        app.listen_at(&apps);
        Room { app, ctx, apps }
    }

    impl Room {
        fn desk(&self) -> Desk {
            let mut desk = Desk::at(Session::new(Box::new(NoFonts), Vec::new()), &self.apps);
            desk.name = "helper".into();
            desk
        }

        /// The assistant does something while the window goes on.
        fn while_open<T: Send>(&mut self, work: impl FnOnce() -> T + Send) -> T {
            self.meanwhile(work, |_, _| {})
        }

        fn meanwhile<T: Send>(&mut self, work: impl FnOnce() -> T + Send, mut user: impl FnMut(&mut App, usize)) -> T {
            std::thread::scope(|s| {
                let job = s.spawn(work);
                let mut frame = 0;
                while !job.is_finished() {
                    user(&mut self.app, frame);
                    self.app.link(&self.ctx);
                    self.app.end_frame(&self.ctx);
                    frame += 1;
                    std::thread::sleep(Duration::from_millis(1));
                }
                job.join().unwrap()
            })
        }
    }

    fn cube(x: f64) -> Value {
        json!({"width": 10, "depth": 10, "height": 10, "position": [x, 0, 0]})
    }

    #[test]
    fn what_the_assistant_does_appears_as_one_step_each() {
        let mut room = room("steps");
        let mut desk = room.desk();
        room.app.run_command("add_box", cube(0.0)).unwrap();
        room.app.end_frame(&room.ctx);
        let steps = room.app.undo_steps();
        room.while_open(|| {
            let at = desk.call("work_in_window", &json!({})).unwrap();
            assert_eq!((&at["working_in"], &at["parts"]), (&json!("open_window"), &json!(1)));
            desk.call("add_box", &cube(20.0)).unwrap();
            desk.call("update_part", &json!({"id": 1, "name": "base"})).unwrap();
            assert_eq!(desk.call("list_parts", &json!({})).unwrap()["parts"].as_array().unwrap().len(), 2);
        });
        assert_eq!(room.app.doc.parts.len(), 2);
        assert_eq!(room.app.doc.part(1).unwrap().name, "base");
        assert_eq!(room.app.undo_steps(), steps + 2);
        assert_eq!(room.app.guest.as_ref().map(|g| (g.name.as_str(), g.changes)), Some(("helper", 2)));
        assert!(room.app.dirty);
        room.app.undo();
        room.app.undo();
        assert_eq!((room.app.doc.parts.len(), room.app.doc.part(1).unwrap().name != "base"), (1, true));
        room.while_open(move || drop(desk));
        assert!(room.app.guest.is_none(), "whoever goes says so");
    }

    #[test]
    fn what_the_user_does_reaches_the_assistant_and_is_never_lost() {
        let mut room = room("user");
        let mut desk = room.desk();
        room.app.run_command("add_box", cube(0.0)).unwrap();
        room.app.end_frame(&room.ctx);
        room.while_open(|| {
            desk.call("work_in_window", &json!({})).unwrap();
            desk.call("add_box", &cube(20.0)).unwrap();
        });
        room.app.run_command("add_box", cube(40.0)).unwrap();
        room.app.selection = vec![1];
        let refused = room.while_open(|| {
            assert_eq!(desk.call("selection_in_window", &json!({})).unwrap()["selected"][0]["id"], 1);
            desk.call("selection_in_window", &json!({"ids": [2]})).unwrap();
            assert!(desk.call("selection_in_window", &json!({"ids": [77]})).is_err());
            assert_eq!(desk.call("list_parts", &json!({})).unwrap()["parts"].as_array().unwrap().len(), 3);
            // Its own last step lies before the user's: it takes nothing back.
            desk.call("undo", &json!({})).unwrap_err()
        });
        assert!(refused.contains("nothing to undo"), "{refused}");
        assert_eq!((room.app.doc.parts.len(), room.app.selection.clone()), (3, vec![2]));
        // The user moves a part in every frame while the assistant works.
        let done = room.meanwhile(|| desk.call("add_box", &cube(60.0)), |app, frame| {
            if frame < 12 {
                app.doc.part_mut(1).unwrap().transform.pos[2] += 1.0;
            }
        });
        let moved = room.app.doc.part(1).unwrap().transform.pos[2];
        assert!((moved - 12.0).abs() < 1e-9, "the user's moves are there: {moved}");
        assert_eq!(room.app.doc.parts.len(), 3 + usize::from(done.is_ok()), "{done:?}");
        // With nobody in between, a step is taken back as a step of its own.
        room.while_open(|| {
            desk.call("add_box", &cube(80.0)).unwrap();
            desk.call("undo", &json!({})).unwrap();
        });
        assert_eq!(room.app.doc.parts.len(), 3 + usize::from(done.is_ok()));
    }

    #[test]
    fn the_user_decides_who_works_where() {
        let mut room = room("decides");
        let mut desk = room.desk();
        desk.session.call("add_box", &cube(0.0)).unwrap();
        room.app.settings.guests = false;
        let why = room.while_open(|| desk.call("work_in_window", &json!({})).unwrap_err());
        assert!(why.contains("Settings"), "{why}");
        assert_eq!(desk.session.doc.parts.len(), 1, "its own project is where it was");
        room.app.settings.guests = true;
        room.while_open(|| {
            assert_eq!(desk.call("work_in_window", &json!({})).unwrap()["parts"], 0);
            for tool in ["open_project", "new_project", "save_script"] {
                assert!(desk.call(tool, &json!({"path": "x.gpb"})).is_err(), "{tool}");
            }
            assert!(desk.call("save_project", &json!({})).unwrap_err().contains("path"));
        });
        // Another project comes to the front: nothing is done in it.
        room.app.new_tab(Document::default(), None);
        let why = room.while_open(|| desk.call("add_box", &cube(0.0)).unwrap_err());
        assert!(why.contains("another project") && room.app.doc.parts.is_empty(), "{why}");
        // A second one takes the place of the first.
        let mut other = room.desk();
        room.while_open(|| {
            other.call("work_in_window", &json!({})).unwrap();
            assert!(desk.call("add_box", &cube(0.0)).unwrap_err().contains("took it over"));
            other.call("add_box", &cube(0.0)).unwrap();
        });
        assert_eq!(room.app.doc.parts.len(), 1);
        // The user ends it, and the assistant finds its own project again.
        crate::together::leave(&mut room.app);
        room.while_open(|| {
            assert!(other.call("add_box", &cube(0.0)).is_err());
            desk.call("work_in_window", &json!({"on": false})).unwrap();
        });
        assert_eq!((room.app.doc.parts.len(), desk.session.doc.parts.len()), (1, 1));
        // Saving is done by the window, which then knows its file.
        let file = room.apps.join("kept.gpb");
        room.while_open(|| {
            other.call("work_in_window", &json!({})).unwrap();
            other.call("save_project", &json!({"path": file})).unwrap();
        });
        assert!(file.is_file() && room.app.path.as_deref() == Some(file.as_path()) && !room.app.dirty);
    }

    #[test]
    fn a_window_that_draws_nothing_still_gives_the_whole_model() {
        let mut room = room("hidden");
        let mut desk = room.desk();
        let file = room.apps.join("model.stl");
        let apps = room.apps.clone();
        room.while_open(|| {
            desk.call("work_in_window", &json!({})).unwrap();
            desk.call("add_box", &cube(0.0)).unwrap();
            let made = Window::open(&apps).unwrap().model(&file).unwrap();
            assert_eq!(made["parts"].as_array().map(Vec::len), Some(1), "{made}");
        });
        assert!(file.is_file());
    }

    #[test]
    fn a_closed_window_gives_the_assistant_its_own_project_back() {
        let mut room = room("closed");
        let mut desk = room.desk();
        desk.session.call("add_box", &cube(0.0)).unwrap();
        room.while_open(|| desk.call("work_in_window", &json!({})).unwrap());
        room.app.listen_at(Path::new(""));
        let why = desk.call("add_box", &cube(0.0)).unwrap_err();
        assert!(why.contains("closed"), "{why}");
        assert_eq!(desk.session.doc.parts.len(), 1);
        assert!(desk.sit(false).unwrap_err().contains("No Mechwright Studio window"));
    }
}
