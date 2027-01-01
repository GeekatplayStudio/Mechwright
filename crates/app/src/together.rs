//! One project, two at work: a program that speaks for an assistant works in
//! the project that is open in the window.
//!
//! The program keeps the calculating to itself. It asks for the project as
//! it stands, works out one change and hands the result back with the number
//! of the state it started from. Is the project another one by then, because
//! the user went on working, the change is refused and worked out again. So
//! nothing the user did is ever written over, and the window does not wait.

use gp_kernel::scene::Document;
use gp_kernel::scene::Id;
use serde_json::{Value, json};

use crate::app::{App, same_design};
use crate::i18n::trf;
use crate::terminal::Level;

/// The longest name of a program that is shown.
const NAME: usize = 40;

/// Who works in the project besides the user.
pub struct Guest {
    /// What each of its requests must carry: whoever came later has another.
    seat: String,
    /// The project it was let into.
    tab: u64,
    pub name: String,
    /// The project as it was last sent or taken, and the number of that state.
    seen: Document,
    state: u64,
    /// Changes it has made.
    pub changes: usize,
}

/// Is the user in the middle of something a change would disturb?
fn busy(app: &App) -> bool {
    app.wake.input(|i| i.pointer.any_down()) || app.drag.is_some() || app.handle_drag.is_some() || !same_design(&app.doc, app.committed())
}

/// May this request be answered now? What only asks always may.
pub fn must_wait(app: &App, ask: &Value) -> bool {
    matches!(ask["do"].as_str(), Some("project" | "change" | "save")) && busy(app)
}

/// Answer one request. An error is a sentence for the assistant.
pub fn answer(app: &mut App, ask: &Value) -> Result<Value, String> {
    let what = ask["do"].as_str().unwrap_or_default();
    if what == "join" {
        return join(app, ask);
    }
    let here = app.guest.as_ref().is_some_and(|g| ask["seat"].as_str() == Some(g.seat.as_str()));
    if what == "leave" {
        if here {
            leave(app);
        }
        return Ok(json!({"ok": true}));
    }
    if !here {
        return Err("The user ended the work in the window, or another program took it over. Ask the user before calling work_in_window again.".into());
    }
    if app.guest.as_ref().is_some_and(|g| g.tab != app.tab_uid()) {
        return Err(format!("The user has another project in front now: {}. Ask them to go back to the first one, or call work_in_window again to work in this one.", app.tab_title(app.active_tab)));
    }
    match what {
        "project" => Ok(project(app, ask["state"].as_u64())),
        "change" => change(app, ask),
        "select" => select(app, ask),
        "save" => save(app, ask),
        _ => Err("There is no such request.".into()),
    }
}

fn join(app: &mut App, ask: &Value) -> Result<Value, String> {
    if !app.settings.guests {
        return Err("The user does not let assistants work in the open project. It is switched on in Settings, Other apps.".into());
    }
    let seat = ask["seat"].as_str().filter(|s| s.len() >= 16).ok_or("Give a `seat`: a word of your own of at least 16 letters.")?.to_owned();
    let name: String = ask["name"].as_str().unwrap_or_default().chars().filter(|c| !c.is_control()).take(NAME).collect();
    // The state numbers go on from the last guest's: none is used twice.
    let state = app.guest.as_ref().map_or(0, |g| g.state) + 1;
    app.guest = Some(Guest { seat, tab: app.tab_uid(), name, seen: app.doc.clone(), state, changes: 0 });
    let who = who(app);
    app.log(Level::Info, "log-link", trf("log-guest-came", &[&who]));
    Ok(overview(app))
}

/// What is open, for whoever comes in.
fn overview(app: &App) -> Value {
    json!({"ok": true, "project": app.tab_title(app.active_tab), "path": app.path, "unsaved": app.dirty, "selected": selected(app)})
}

/// The name of the program that works here, or a word for it.
pub fn who(app: &App) -> String {
    app.guest.as_ref().map(|g| g.name.clone()).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| crate::i18n::tr("guest"))
}

/// The guest goes, or is shown out.
pub fn leave(app: &mut App) {
    let who = who(app);
    if app.guest.take().is_some() {
        app.log(Level::Info, "log-link", trf("log-guest-went", &[&who]));
    }
}

/// The number of the state the project is in now. Where the joints stand
/// while a motion plays makes no new one.
fn state(app: &mut App) -> u64 {
    let App { guest, doc, .. } = app;
    let Some(guest) = guest else { return 0 };
    if !same_design(&guest.seen, doc) || guest.seen.plates != doc.plates {
        guest.state += 1;
    }
    guest.state
}

fn project(app: &mut App, known: Option<u64>) -> Value {
    let state = state(app);
    let (path, doc) = (app.path.clone(), app.doc.clone());
    let Some(guest) = &mut app.guest else { return Value::Null };
    if known == Some(state) && guest.seen == doc {
        return json!({"ok": true, "state": state, "same": true, "path": path});
    }
    guest.seen = doc;
    json!({"ok": true, "state": state, "path": path, "document": guest.seen})
}

fn change(app: &mut App, ask: &Value) -> Result<Value, String> {
    let now = state(app);
    if ask["state"].as_u64() != Some(now) {
        return Ok(json!({"ok": true, "stale": true}));
    }
    let mut doc = Document::from_json(&ask["document"].to_string()).map_err(|e| e.to_string())?;
    // A joint the guest left alone stands where it stands by now.
    if let Some(guest) = &app.guest {
        for joint in &mut doc.joints {
            let at = |d: &Document| d.joints.iter().find(|j| j.id == joint.id).map(|j| j.value);
            if at(&guest.seen) == Some(joint.value) {
                joint.value = at(&app.doc).unwrap_or(joint.value);
            }
        }
    }
    let (who, tool) = (who(app), ask["tool"].as_str().unwrap_or_default().chars().take(NAME).collect::<String>());
    app.log(Level::Info, "log-link", trf("log-guest-did", &[&who, &tool]));
    app.take_change(doc);
    let doc = app.doc.clone();
    let Some(guest) = &mut app.guest else { return Err("The window has no project.".into()) };
    guest.seen = doc;
    guest.state += 1;
    guest.changes += 1;
    Ok(json!({"ok": true, "state": guest.state}))
}

fn selected(app: &App) -> Vec<Value> {
    app.selection.iter().filter_map(|id| app.doc.part(*id)).map(|p| json!({"id": p.id, "name": p.name})).collect()
}

fn select(app: &mut App, ask: &Value) -> Result<Value, String> {
    if let Some(ids) = ask.get("ids").filter(|i| !i.is_null()) {
        let ids: Vec<Id> = serde_json::from_value(ids.clone()).map_err(|_| "`ids` must be a list of part numbers.")?;
        if let Some(id) = ids.iter().find(|id| app.doc.part(**id).is_none()) {
            return Err(format!("There is no part with id {id}; call list_parts."));
        }
        app.selection = ids;
    }
    Ok(json!({"ok": true, "selected": selected(app)}))
}

fn save(app: &mut App, ask: &Value) -> Result<Value, String> {
    let path = match ask["path"].as_str() {
        Some(text) => crate::link::project_file(text)?,
        None => app.path.clone().ok_or("Give a `path`: this project has not been saved before.")?,
    };
    if (0..app.tabs.len()).any(|i| i != app.active_tab && app.tab_path(i).is_some_and(|p| p == path)) {
        return Err("Another project that is open in the window is kept in that file. Give another `path`.".into());
    }
    if !app.save_tab(app.active_tab, path.clone()) {
        return Err(format!("The project could not be written to {}.", path.display()));
    }
    Ok(json!({"ok": true, "path": path}))
}
