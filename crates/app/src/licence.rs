//! The licence: free for personal, noncommercial use, and a key for
//! commercial use, which is sold on Gumroad.
//!
//! A key is asked about when it is added, when Check now is pressed, and
//! every two weeks when the program starts. What is sent is the key and the
//! number of the product, nothing else. Without the net a licence stays
//! what it was. Nothing in the program is locked without one: it is a
//! matter of what the user may do, not of what the program can do.
//!
//! What is made under a licence is noted by the kernel: see its `licence.rs`.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

use eframe::egui::{self, RichText, Ui};
use egui_phosphor::regular as icon;
use gp_kernel::export::write_atomic;
use gp_kernel::licence::{self as made, Item};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::app::{App, ToastKind, data_dir};
use crate::i18n::{tr, trf};

/// The product on Gumroad: the page where a licence is bought, and its
/// `product_id`, which the page of its contents shows beside the licence
/// key. Neither is secret. While they are empty nothing is on sale, and the
/// window says so.
const SHOP: &str = "https://geekatplay.gumroad.com/l/mechwright";
const PRODUCT: &str = "kRM9wTsY1KtMvH--_2u-jw==";

const ASK: &str = "https://api.gumroad.com/v2/licenses/verify";
/// A key may be added this many times for each person it was bought for: a
/// few computers, and the same ones after they were set up again.
const TIMES: u64 = 5;
/// Seconds between two questions asked without being told to.
const AGAIN: u64 = 14 * 24 * 3600;

/// A licence as it is kept on this computer.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub key: String,
    /// The number of the order. It goes into files; the key never does.
    pub number: String,
    pub buyer: String,
    pub people: u64,
    /// The day it was bought: 2026-12-31.
    pub bought: String,
    /// When it was asked about last, seconds since 1970.
    pub checked: u64,
    /// Why it holds no longer.
    pub ended: Option<End>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum End {
    /// The money went back.
    Refunded,
    /// A membership ran out.
    Over,
    /// Switched off by the seller, or the key is not known any more.
    Off,
}

#[derive(Clone, Debug, PartialEq)]
enum Refusal {
    Shape,
    Unknown,
    Ended(End),
    /// Added too many times.
    Full(u64),
    Net(String),
}

enum Answer {
    Added(Result<Kept, Refusal>),
    Checked(Result<Kept, Refusal>),
}

#[derive(Default)]
pub struct State {
    pub open: bool,
    kept: Option<Kept>,
    /// What is typed in the field.
    key: String,
    answers: Option<Receiver<Answer>>,
    /// What came of the last question, and whether it is bad news.
    said: Option<(String, bool)>,
    /// Asked for by hand: then good news is said, too.
    by_hand: bool,
    items: Vec<Item>,
    /// The window looks as it does when licences are on sale.
    sale: bool,
    started: bool,
}

fn on_sale() -> bool {
    !PRODUCT.is_empty() && !SHOP.is_empty()
}

fn file() -> PathBuf {
    data_dir().join("licence.json")
}

fn list() -> PathBuf {
    data_dir().join("licence-items.json")
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Make the kept licence the one in force.
pub fn load() -> Option<Kept> {
    let kept: Option<Kept> = std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str(&t).ok());
    hold(kept.as_ref());
    kept
}

fn hold(kept: Option<&Kept>) {
    let good = kept.filter(|k| k.ended.is_none() && !k.number.is_empty());
    made::set(good.map(|k| k.number.as_str()), Some(list()));
}

fn keep(kept: &Kept) -> Result<(), String> {
    let _ = std::fs::create_dir_all(data_dir());
    let text = serde_json::to_string_pretty(kept).map_err(|e| e.to_string())?;
    write_atomic(&file(), text.as_bytes()).map_err(|e| e.to_string())?;
    hold(Some(kept));
    Ok(())
}

/// A key as Gumroad writes it, whatever way it was typed or copied.
fn tidy(key: &str) -> Option<String> {
    let bare: String = key.chars().filter(|c| !c.is_whitespace() && *c != '-').map(|c| c.to_ascii_uppercase()).collect();
    (bare.len() == 32 && bare.chars().all(|c| c.is_ascii_hexdigit())).then(|| [0, 8, 16, 24].map(|i| &bare[i..i + 8]).join("-"))
}

/// Whether a moment like 2026-12-31T10:20:30Z is over. Both are written the
/// same way, so that the later one is the greater text.
fn is_over(moment: &str, now: u64) -> bool {
    moment.len() >= 19 && moment.as_bytes()[..19] <= gp_kernel::step::moment(now).as_bytes()[..19]
}

/// What Gumroad says about a key, and how often it was added.
fn read(answer: &str, key: &str, now: u64) -> Result<(Kept, u64), Refusal> {
    let v: Value = serde_json::from_str(answer).map_err(|_| Refusal::Net(tr("licence-odd-answer")))?;
    if v["success"] != true {
        // Its words are all there is to tell one reason from another.
        let why = v["message"].as_str().unwrap_or_default();
        return Err(if why.contains("disabled") {
            Refusal::Ended(End::Off)
        } else if why.contains("expired") {
            Refusal::Ended(End::Over)
        } else if why.contains("does not exist") {
            Refusal::Unknown
        } else {
            Refusal::Net(if why.is_empty() { tr("licence-odd-answer") } else { why.to_owned() })
        });
    }
    let p = &v["purchase"];
    let yes = |name: &str| p[name] == true;
    if yes("refunded") || yes("chargebacked") || (yes("disputed") && !yes("dispute_won")) {
        return Err(Refusal::Ended(End::Refunded));
    }
    if ["subscription_ended_at", "subscription_cancelled_at", "subscription_failed_at"].iter().any(|n| p[*n].as_str().is_some_and(|t| is_over(t, now))) {
        return Err(Refusal::Ended(End::Over));
    }
    let number = match &p["order_number"] {
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        // A customer brought over from elsewhere has no order.
        _ => key.chars().take(8).collect(),
    };
    let people = if yes("is_multiseat_license") { p["quantity"].as_u64().unwrap_or(1).max(1) } else { 1 };
    let bought = p["sale_timestamp"].as_str().and_then(|t| t.get(..10)).unwrap_or_default().to_owned();
    let kept = Kept { key: key.to_owned(), number, buyer: p["email"].as_str().unwrap_or_default().to_owned(), people, bought, checked: now, ended: None };
    Ok((kept, v["uses"].as_u64().unwrap_or(0)))
}

/// Ask Gumroad. `count` notes that the key is being added.
fn ask(key: &str, count: bool) -> Result<(Kept, u64), Refusal> {
    let product: String = PRODUCT.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect();
    let body = format!("product_id={product}&license_key={key}&increment_uses_count={count}");
    let answer = crate::update::curl_with(&["--max-time", "20", "--data", "@-", ASK], &body).map_err(Refusal::Net)?;
    read(&String::from_utf8_lossy(&answer), key, now())
}

/// Ask about a key, and take it.
fn add(key: &str) -> Result<Kept, Refusal> {
    let key = tidy(key).ok_or(Refusal::Shape)?;
    let (kept, times) = ask(&key, false)?;
    if times >= TIMES * kept.people {
        return Err(Refusal::Full(times));
    }
    ask(&key, true).map(|found| found.0)
}

fn say(why: &Refusal) -> String {
    match why {
        Refusal::Shape => tr("licence-bad-shape"),
        Refusal::Unknown => tr("licence-unknown"),
        Refusal::Ended(end) => tr(end.text()),
        Refusal::Full(times) => trf("licence-full", &[times]),
        Refusal::Net(why) => trf("licence-no-net", &[why]),
    }
}

impl End {
    fn text(self) -> &'static str {
        match self {
            End::Refunded => "licence-refunded",
            End::Over => "licence-over",
            End::Off => "licence-off",
        }
    }
}

/// What a check has found out about the licence that is kept. None: nothing.
fn after_check(kept: &Kept, found: Result<Kept, Refusal>) -> Option<Kept> {
    let end = match found {
        Ok(new) => return Some(new),
        Err(Refusal::Ended(end)) => end,
        Err(Refusal::Unknown) => End::Off,
        Err(_) => return None,
    };
    Some(Kept { ended: Some(end), checked: now(), ..kept.clone() })
}

/// `mechwright --licence`, with a key, "remove" or nothing.
pub fn command(what: Option<&str>) -> Result<(), String> {
    match what {
        None => match load() {
            Some(k) if k.ended.is_none() => println!("Commercial licence {} for {}, bought {}", k.number, k.people, k.bought),
            Some(k) => println!("Commercial licence {}: no longer valid. Free for personal, noncommercial use", k.number),
            None => println!("No commercial licence. Free for personal, noncommercial use"),
        },
        Some("remove") => remove()?,
        Some(_) if !on_sale() => return Err("licences are not on sale yet".into()),
        Some(key) => {
            let kept = add(key).map_err(|e| say(&e))?;
            keep(&kept)?;
            println!("Commercial licence {} for {}", kept.number, kept.people);
        }
    }
    Ok(())
}

fn remove() -> Result<(), String> {
    hold(None);
    match std::fs::remove_file(file()) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

impl State {
    /// A commercial licence is in force.
    pub fn held(&self) -> bool {
        self.kept.as_ref().is_some_and(|k| k.ended.is_none())
    }
}

/// In one line, for About.
pub fn short(state: &State) -> String {
    match &state.kept {
        Some(k) if k.ended.is_none() => trf("licence-held", &[&k.number]),
        _ => tr("licence-personal"),
    }
}

pub fn open(app: &mut App) {
    let s = &mut app.licence;
    s.open = true;
    s.said = None;
    s.items = made::read(&list()).unwrap_or_default();
    s.items.sort_by_key(|i| std::cmp::Reverse(i.last));
}

/// For pictures of the manual and for trying the window.
pub fn pretend(app: &mut App, what: &str) {
    open(app);
    app.licence.sale = true;
    let kept = Kept { key: String::new(), number: "524459935".into(), buyer: "workshop@example.com".into(), people: 2, bought: "2026-12-31".into(), checked: 1_798_700_000, ended: (what == "ended").then_some(End::Over) };
    if !what.is_empty() {
        app.licence.kept = Some(kept);
        app.licence.items = [("Gearbox.3mf", 3), ("Gearbox.gpb", 12), ("Wall hook.stl", 1)].map(|(name, times)| Item { file: PathBuf::from("Projects").join(name), licence: "524459935".into(), first: 1_798_600_000, last: 1_798_690_000, times }).to_vec();
    }
}

fn begin(app: &mut App, work: impl FnOnce() -> Answer + Send + 'static, by_hand: bool) {
    let (send, answers) = channel();
    std::thread::spawn(move || {
        let _ = send.send(work());
    });
    (app.licence.answers, app.licence.by_hand, app.licence.said) = (Some(answers), by_hand, None);
}

fn check(app: &mut App, by_hand: bool) {
    if let Some(key) = app.licence.kept.as_ref().map(|k| k.key.clone()).filter(|_| app.licence.answers.is_none() && on_sale()) {
        begin(app, move || Answer::Checked(ask(&key, false).map(|f| f.0)), by_hand);
    }
}

fn at_start(app: &mut App) {
    if cfg!(test) {
        return;
    }
    app.licence.kept = load();
    let quiet = std::env::var_os("MECHWRIGHT_PLAY").is_some();
    if !quiet && app.licence.kept.as_ref().is_some_and(|k| k.ended.is_none() && now().saturating_sub(k.checked) >= AGAIN) {
        check(app, false);
    }
}

fn take(app: &mut App, answer: Answer) {
    let (new, good) = match answer {
        Answer::Added(Ok(k)) => (k, tr("licence-added")),
        Answer::Checked(found) => {
            let Some(old) = app.licence.kept.clone() else { return };
            let why = found.as_ref().err().map(say);
            match after_check(&old, found) {
                Some(new) => {
                    let text = why.unwrap_or_else(|| tr("licence-checked"));
                    if new.ended.is_some() && !app.licence.open {
                        app.toast(text.clone(), ToastKind::Bad);
                    }
                    (new, text)
                }
                None => {
                    if app.licence.by_hand {
                        app.licence.said = why.map(|w| (w, true));
                    }
                    return;
                }
            }
        }
        Answer::Added(Err(why)) => {
            app.licence.said = Some((say(&why), true));
            return;
        }
    };
    let bad = new.ended.is_some();
    app.licence.said = Some(match keep(&new) {
        Ok(()) => (good, bad),
        Err(e) => (trf("licence-not-kept", &[&e]), true),
    });
    app.licence.key.clear();
    app.licence.kept = Some(new);
}

/// The list as a table that any spreadsheet reads.
fn table(items: &[Item]) -> String {
    let cell = |t: &str| format!("\"{}\"", t.replace('"', "\"\""));
    let day = |t: u64| gp_kernel::step::moment(t)[..10].to_owned();
    let mut out = ["licence-col-file", "licence-col-number", "licence-col-first", "licence-col-last", "licence-col-times"].map(|k| cell(&tr(k))).join(",") + "\r\n";
    for i in items {
        out += &[cell(&i.file.display().to_string()), cell(&i.licence), day(i.first), day(i.last), i.times.to_string()].join(",");
        out += "\r\n";
    }
    // The mark tells Excel that letters are not those of one country only.
    format!("\u{feff}{out}")
}

fn save_table(app: &mut App) {
    let Some(path) = rfd::FileDialog::new().add_filter("CSV", &["csv"]).set_file_name("Mechwright licence.csv").save_file() else { return };
    match write_atomic(&path, table(&app.licence.items).as_bytes()) {
        Ok(()) => app.toast(trf("licence-table-saved", &[&path.display()]), ToastKind::Good),
        Err(e) => app.toast(e.to_string(), ToastKind::Bad),
    }
}

enum Press {
    Add,
    Check,
    Remove,
    Table,
    Buy,
}

/// Take what the threads have brought, and show the window.
pub fn show(app: &mut App, ctx: &egui::Context, frame: egui::Frame) {
    if !app.licence.started {
        app.licence.started = true;
        app.licence.sale |= on_sale();
        at_start(app);
    }
    if let Some(answer) = app.licence.answers.as_ref().and_then(|a| a.try_recv().ok()) {
        app.licence.answers = None;
        take(app, answer);
    }
    if app.licence.answers.is_some() {
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }
    if !app.licence.open {
        return;
    }
    let skin = app.skin.clone();
    let (mut open, mut press) = (true, None);
    let state = &mut app.licence;
    let (busy, sale) = (state.answers.is_some(), state.sale);
    egui::Window::new(format!("{}  {}", icon::CERTIFICATE, tr("licence-title"))).id(egui::Id::unique("licence-window")).frame(frame).collapsible(false).resizable(false).pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center()).open(&mut open).show(ctx, |ui| {
        ui.set_width(skin.sized(440.0).min(ctx.content_rect().width() - 60.0));
        crate::access::kept(ui, "licence", |ui| {
            crate::access::tall(ui, |ui| {
                let note = |ui: &mut Ui, text: String| ui.add(egui::Label::new(RichText::new(text).color(skin.muted)).wrap());
                let good = state.kept.as_ref().filter(|k| k.ended.is_none());
                ui.horizontal(|ui| {
                    ui.label(crate::fonts::strong(good.map_or_else(|| tr("licence-personal"), |k| trf("licence-held", &[&k.number])), skin.sized(15.0)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| crate::ui::help_button(ui, "licence", &tr("licence-title")));
                });
                match good {
                    Some(k) => {
                        note(ui, trf("licence-for", &[&k.people, &k.buyer, &k.bought]));
                        note(ui, trf("licence-last-check", &[&&gp_kernel::step::moment(k.checked)[..10]]));
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if ui.add_enabled(!busy && sale, egui::Button::new(tr("licence-check"))).on_hover_text(tr("licence-check-hint")).on_disabled_hover_text(tr(if busy { "licence-asking" } else { "licence-not-on-sale" })).clicked() {
                                press = Some(Press::Check);
                            }
                            if ui.button(tr("licence-remove")).on_hover_text(tr("licence-remove-hint")).clicked() {
                                press = Some(Press::Remove);
                            }
                            if busy {
                                ui.spinner();
                            }
                        });
                    }
                    None => {
                        if let Some(end) = state.kept.as_ref().and_then(|k| k.ended) {
                            ui.add(egui::Label::new(RichText::new(tr(end.text())).color(skin.danger)).wrap());
                            ui.add_space(4.0);
                        }
                        ui.add(egui::Label::new(tr("licence-rule")).wrap());
                        ui.add_space(8.0);
                        let label = ui.label(RichText::new(tr("licence-key")).color(skin.muted)).id;
                        ui.add_enabled_ui(sale && !busy, |ui| {
                            ui.horizontal(|ui| {
                                let field = ui.add(egui::TextEdit::singleline(&mut state.key).hint_text(tr("licence-key-hint")).desired_width(ui.available_width() - skin.sized(130.0))).labelled_by(label).on_disabled_hover_text(tr("licence-not-on-sale"));
                                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                let typed = !state.key.trim().is_empty();
                                let why = tr(if busy { "licence-asking" } else if sale { "licence-no-key" } else { "licence-not-on-sale" });
                                if ui.add_enabled(typed, egui::Button::new(tr("licence-add"))).on_disabled_hover_text(why).clicked() || (enter && typed) {
                                    press = Some(Press::Add);
                                }
                                if busy {
                                    ui.spinner();
                                }
                            });
                        });
                        ui.add_space(8.0);
                        ui.add_enabled_ui(sale, |ui| {
                            if crate::ui::primary_button(ui, &skin, &tr("licence-buy")).on_hover_text(tr("licence-buy-hint")).on_disabled_hover_text(tr("licence-not-on-sale")).clicked() {
                                press = Some(Press::Buy);
                            }
                        });
                        if !sale {
                            note(ui, tr("licence-not-on-sale"));
                        }
                    }
                }
                if let Some((text, bad)) = &state.said {
                    ui.add_space(6.0);
                    ui.add(egui::Label::new(RichText::new(text).color(if *bad { skin.danger } else { skin.text })).wrap());
                }
                if good.is_none() && state.items.is_empty() {
                    return;
                }
                ui.add_space(10.0);
                ui.separator();
                ui.label(crate::fonts::strong(tr("licence-items"), skin.sized(13.0)));
                if state.items.is_empty() {
                    note(ui, tr("licence-items-none"));
                    return;
                }
                note(ui, tr("licence-items-about"));
                ui.add_space(4.0);
                let name = ui.available_width() - skin.sized(220.0);
                egui::ScrollArea::vertical().max_height(skin.sized(180.0)).auto_shrink([false, true]).show(ui, |ui| {
                    crate::access::scroll_keys(ui);
                    egui::Grid::new("licence-items").num_columns(3).striped(true).spacing([16.0, 4.0]).show(ui, |ui| {
                        for head in ["licence-col-file", "licence-col-number", "licence-col-last"] {
                            ui.label(RichText::new(tr(head)).color(skin.muted).small());
                        }
                        ui.end_row();
                        for item in &state.items {
                            ui.horizontal(|ui| {
                                ui.set_width(name);
                                ui.add(egui::Label::new(item.file.file_name().unwrap_or_default().to_string_lossy()).truncate()).on_hover_text(item.file.display().to_string());
                            });
                            ui.label(&item.licence);
                            ui.label(&gp_kernel::step::moment(item.last)[..10]);
                            ui.end_row();
                        }
                    });
                });
                ui.add_space(6.0);
                if ui.button(tr("licence-save-table")).on_hover_text(tr("licence-save-table-hint")).clicked() {
                    press = Some(Press::Table);
                }
            });
        });
    });
    state.open &= open;
    match press {
        Some(Press::Add) => {
            let key = state.key.clone();
            begin(app, move || Answer::Added(add(&key)), true);
        }
        Some(Press::Check) => check(app, true),
        Some(Press::Remove) => match remove() {
            Ok(()) => (app.licence.kept, app.licence.said) = (None, Some((tr("licence-removed"), false))),
            Err(e) => app.licence.said = Some((e, true)),
        },
        Some(Press::Table) => save_table(app),
        Some(Press::Buy) => ctx.open_url(egui::OpenUrl::new_tab(SHOP)),
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const KEY: &str = "0A1B2C3D-0A1B2C3D-0A1B2C3D-0A1B2C3D";
    /// 2026-12-31, about noon.
    const NOW: u64 = 1_798_718_400;

    fn answer(change: Value) -> String {
        let mut p = json!({"email": "a@example.com", "order_number": 524_459_935, "quantity": 1, "is_multiseat_license": false, "sale_timestamp": "2026-12-01T19:38:56Z", "refunded": false, "disputed": false, "dispute_won": false, "chargebacked": false, "subscription_ended_at": null, "subscription_cancelled_at": null, "subscription_failed_at": null});
        for (k, v) in change.as_object().unwrap() {
            p[k] = v.clone();
        }
        json!({"success": true, "uses": 3, "purchase": p}).to_string()
    }

    #[test]
    fn a_key_is_read_however_it_was_copied() {
        assert_eq!(tidy(" 0a1b2c3d-0A1B2C3D 0a1b2c3d\n-0a1b2c3d ").as_deref(), Some(KEY));
        assert_eq!(tidy("0a1b2c3d-0A1B2C3D"), None);
        // Nothing but a key gets into the question.
        assert_eq!(tidy("0A1B2C3D-0A1B2C3D-0A1B2C3D-0A1B2C&D"), None);
    }

    #[test]
    fn a_good_key_gives_its_order_and_people() {
        let (k, times) = read(&answer(json!({})), KEY, NOW).unwrap();
        assert_eq!((k.number.as_str(), k.people, k.bought.as_str(), times, k.ended), ("524459935", 1, "2026-12-01", 3, None));
        let k = read(&answer(json!({"is_multiseat_license": true, "quantity": 4})), KEY, NOW).unwrap().0;
        assert_eq!(k.people, 4);
    }

    #[test]
    fn a_key_that_was_paid_back_or_has_run_out_is_refused() {
        for (change, end) in [
            (json!({"refunded": true}), End::Refunded),
            (json!({"chargebacked": true}), End::Refunded),
            (json!({"disputed": true}), End::Refunded),
            (json!({"subscription_cancelled_at": "2026-12-30T00:00:00Z"}), End::Over),
            (json!({"subscription_failed_at": "2026-01-30T00:00:00Z"}), End::Over),
        ] {
            assert_eq!(read(&answer(change), KEY, NOW).unwrap_err(), Refusal::Ended(end));
        }
        // A dispute that was won, and a membership that runs to the end of
        // the month it was paid for.
        assert!(read(&answer(json!({"disputed": true, "dispute_won": true})), KEY, NOW).is_ok());
        assert!(read(&answer(json!({"subscription_cancelled_at": "2027-01-20T00:00:00Z"})), KEY, NOW).is_ok());
    }

    #[test]
    fn refusals_are_told_apart() {
        let no = |m: &str| read(&json!({"success": false, "message": m}).to_string(), KEY, NOW).unwrap_err();
        assert_eq!(no("That license does not exist for the provided product."), Refusal::Unknown);
        assert_eq!(no("This license key has been disabled."), Refusal::Ended(End::Off));
        assert_eq!(no("Access to the purchase associated with this license has expired."), Refusal::Ended(End::Over));
        assert!(matches!(no("Something else"), Refusal::Net(_)));
        assert!(matches!(read("<html>", KEY, NOW).unwrap_err(), Refusal::Net(_)));
    }

    #[test]
    fn a_licence_is_only_lost_when_the_seller_says_so() {
        let kept = read(&answer(json!({})), KEY, NOW).unwrap().0;
        assert_eq!(after_check(&kept, Err(Refusal::Net("no net".into()))), None);
        assert_eq!(after_check(&kept, Err(Refusal::Unknown)).unwrap().ended, Some(End::Off));
        // A membership that is paid again is good again.
        let lost = after_check(&kept, Err(Refusal::Ended(End::Over))).unwrap();
        assert_eq!(after_check(&lost, Ok(kept.clone())).unwrap().ended, None);
    }

    #[test]
    fn the_table_opens_in_a_spreadsheet() {
        let text = table(&[Item { file: "a \"b\", c.stl".into(), licence: "7".into(), first: NOW, last: NOW, times: 2 }]);
        assert!(text.ends_with("\"a \"\"b\"\", c.stl\",\"7\",2026-12-31,2026-12-31,2\r\n"), "{text}");
    }
}
