//! Proven designs: real machines and holders that somebody printed, to look
//! at before making something of the same kind. Only facts and links are
//! here; the designs belong to their makers.

use eframe::egui::{self, RichText, Ui};
use egui_phosphor::regular as icon;
use gp_kernel::examples::{self, Example, Proof};

use crate::app::{App, ToastKind};
use crate::i18n::{tr, trf};
use crate::skin::Skin;

/// What the page shows.
#[derive(Default)]
pub struct State {
    category: Option<&'static str>,
    /// Only designs with this mechanism.
    word: Option<&'static str>,
    only_others: bool,
    /// The design whose facts are open, by its name.
    open: Option<&'static str>,
    /// Bring the open one into sight in the next frame.
    reveal: bool,
}

impl State {
    /// Open one design, whatever was chosen before.
    pub fn show(&mut self, name: &'static str) {
        *self = State { open: Some(name), reveal: true, ..State::default() };
    }

    /// Only the designs with a mechanism.
    pub fn about(&mut self, word: &'static str) {
        *self = State { word: Some(word), ..State::default() };
    }
}

/// The mechanisms of the designs, and the thing of the Library that makes one.
const MAKES: &[(&str, &str)] = &[
    ("spur gears", "add-gear"),
    ("herringbone gears", "add-gear"),
    ("planetary", "add-planetary"),
    ("rack", "add-rack"),
    ("cam", "add-cam"),
    ("ratchet", "add-ratchet"),
    ("geneva", "add-geneva"),
    ("escapement", "add-escapement"),
    ("linkage", "add-four-bar"),
    ("belt", "add-belt-drive"),
    ("chain", "add-chain-drive"),
    ("cycloidal", "add-cycloidal"),
    ("strain wave", "add-strain-wave"),
    ("spring", "add-coil-spring"),
    ("mainspring", "add-clock-spring"),
    ("snap fit", "add-snap-hook"),
    ("print-in-place hinge", "add-pin-hinge"),
    ("bearing", "add-bearing"),
    ("motor", "add-gear-motor"),
];

fn with(word: &str) -> impl Iterator<Item = &'static Example> {
    examples::library().iter().filter(move |e| e.mechanisms.iter().any(|m| m == word))
}

/// The mechanism that a form makes, if printed designs use it.
fn word_of(key: &str) -> Option<&'static str> {
    let word = MAKES.iter().find(|m| m.1 == key)?.0;
    with(word).next().map(|_| word)
}

/// The words for a category or a mechanism, in the language of the window.
fn named(kind: &str, word: &str) -> String {
    tr(&format!("{kind}-{}", word.replace(' ', "-")))
}

/// In a form: how many printed designs use such a mechanism. Gives back the
/// mechanism when they are asked for.
pub fn line(ui: &mut Ui, skin: &Skin, key: &str) -> Option<&'static str> {
    let word = word_of(key)?;
    let text = RichText::new(format!("{}  {}", icon::SEAL_CHECK, trf("proven-line", &[&with(word).count()]))).color(skin.accent_2).small();
    ui.add(egui::Button::new(text).frame(false).wrap()).on_hover_text(tr("proven-line-hint")).clicked().then_some(word)
}

fn badge(skin: &Skin, proof: Proof) -> RichText {
    match proof {
        Proof::Others => RichText::new(format!("{}  {}", icon::SEAL_CHECK, tr("proven-others"))).color(skin.success).small(),
        Proof::Maker => RichText::new(format!("{}  {}", icon::CHECK, tr("proven-maker"))).color(skin.muted).small(),
    }
}

/// The designs that answer the search of the Library. Gives back the one picked.
pub fn found(ui: &mut Ui, skin: &Skin, designs: &[&'static Example]) -> Option<&'static str> {
    if designs.is_empty() {
        return None;
    }
    ui.add_space(6.0);
    ui.label(RichText::new(trf("proven-found", &[&designs.len()])).color(skin.muted).small());
    let mut picked = None;
    for e in designs.iter().take(8) {
        if ui.add(egui::Button::new(format!("{}   {} · {}", icon::SEAL_CHECK, e.name, e.maker)).frame(false).truncate()).clicked() {
            picked = Some(e.name.as_str());
        }
    }
    picked
}

fn chosen(state: &State) -> Vec<&'static Example> {
    let fits = |e: &&Example| state.category.is_none_or(|c| e.category == c) && state.word.is_none_or(|w| e.mechanisms.iter().any(|m| m == w)) && (!state.only_others || e.proof == Proof::Others);
    examples::library().iter().filter(fits).collect()
}

/// Every value once, sorted by its name in the language of the window.
fn once(kind: &str, all: impl Iterator<Item = &'static str>) -> Vec<(&'static str, String)> {
    let mut list: Vec<_> = all.collect::<std::collections::BTreeSet<_>>().into_iter().map(|w| (w, named(kind, w))).collect();
    list.sort_by(|a, b| a.1.cmp(&b.1));
    list
}

fn filter(ui: &mut Ui, id: &str, kind: &str, all: &str, wide: f32, value: &mut Option<&'static str>, list: &[(&'static str, String)]) {
    let shown = value.map_or_else(|| tr(all), |w| named(kind, w));
    let combo = egui::ComboBox::from_id_salt(id).width(wide).truncate().selected_text(shown).show_ui(ui, |ui| {
        ui.selectable_value(value, None, tr(all));
        for (word, name) in list {
            ui.selectable_value(value, Some(word), name);
        }
    });
    combo.response.accessible_name(tr(all));
}

/// The page in the Library. Gives back a thing whose form is asked for.
pub fn page(app: &mut App, ui: &mut Ui, height: f32) -> Option<&'static str> {
    let skin = app.skin.clone();
    let mut make = None;
    let mut visit = None;
    let state = &mut app.library.proven;
    ui.horizontal(|ui| {
        ui.add(egui::Label::new(RichText::new(tr("proven-about")).weak().small()).wrap());
    });
    ui.horizontal_wrapped(|ui| {
        let wide = ((ui.available_width() - 24.0) / 2.0).clamp(90.0, 190.0);
        filter(ui, "proven-category", "proven-kind", "proven-all-kinds", wide, &mut state.category, &once("proven-kind", examples::library().iter().map(|e| e.category.as_str())));
        filter(ui, "proven-word", "proven-part", "proven-all-parts", wide, &mut state.word, &once("proven-part", examples::library().iter().flat_map(|e| e.mechanisms.iter().map(String::as_str))));
    });
    crate::ui::checkbox(ui, &mut state.only_others, tr("proven-only-others")).on_hover_text(tr("proven-only-others-hint"));
    let list = chosen(state);
    let russian = crate::i18n::language() == "ru";
    let room = (height - 96.0).max(110.0);
    egui::ScrollArea::vertical().id_salt("proven-list").max_height(room).auto_shrink([false, true]).show(ui, |ui| {
        for e in &list {
            let on = state.open == Some(e.name.as_str());
            let arrow = if on { icon::CARET_DOWN } else { icon::CARET_RIGHT };
            let head = ui.add(egui::Button::selectable(on, format!("{arrow}  {} · {}", e.name, e.maker)).truncate().min_size(egui::Vec2::new(ui.available_width() - 8.0, 26.0)));
            if on && std::mem::take(&mut state.reveal) {
                head.scroll_to_me(Some(egui::Align::TOP));
            }
            if head.clicked() {
                state.open = (!on).then_some(e.name.as_str());
            }
            if !on {
                continue;
            }
            ui.indent(("proven", &e.name), |ui| {
                let text = |ui: &mut Ui, t: RichText| ui.add(egui::Label::new(t).wrap());
                text(ui, RichText::new(if russian { &e.about_ru } else { &e.about }));
                text(ui, badge(&skin, e.proof));
                text(ui, RichText::new(if russian { &e.evidence_ru } else { &e.evidence }).weak().small());
                let licence = if e.licence.is_empty() { tr("proven-licence-unknown") } else { trf("proven-licence", &[&e.licence]) };
                text(ui, RichText::new(licence).weak().small());
                ui.horizontal_wrapped(|ui| {
                    for (name, address) in [("proven-open", &e.url), ("proven-evidence", &e.evidence_url)] {
                        if ui.button(format!("{}  {}", icon::ARROW_SQUARE_OUT, tr(name))).on_hover_text(address).clicked() {
                            visit = Some(address.as_str());
                        }
                    }
                });
                let mut keys: Vec<&'static str> = MAKES.iter().filter(|m| e.mechanisms.iter().any(|x| x == m.0)).map(|m| m.1).collect();
                keys.dedup();
                if !keys.is_empty() {
                    ui.label(RichText::new(tr("proven-make")).weak().small());
                    ui.horizontal_wrapped(|ui| {
                        for key in keys {
                            if ui.button(tr(key)).clicked() {
                                make = Some(key);
                            }
                        }
                    });
                }
                ui.add_space(6.0);
            });
        }
        if list.is_empty() {
            ui.label(RichText::new(tr("cmd-none")).weak());
        }
        crate::access::follow(ui);
    });
    if let Some(address) = visit {
        if let Err(e) = crate::app::open_page(address) {
            app.toast(trf("proven-no-browser", &[&address, &e]), ToastKind::Bad);
        }
    }
    make
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_design_can_be_read_opened_and_filtered() {
        for e in examples::library() {
            for lang in ["en", "ru"] {
                let has = |kind: &str, word: &str| {
                    let key = format!("{kind}-{}", word.replace(' ', "-"));
                    assert_ne!(crate::i18n::tr_in(lang, &key), key, "no name in {lang}");
                };
                has("proven-kind", &e.category);
                e.mechanisms.iter().for_each(|m| has("proven-part", m));
            }
            for address in [&e.url, &e.evidence_url] {
                assert!(address.starts_with("https://") && !address.contains(char::is_whitespace), "{address} is not opened");
            }
        }
        let others = chosen(&State { only_others: true, ..State::default() });
        assert!(!others.is_empty() && others.len() < examples::library().len());
    }

    #[test]
    fn every_mechanism_leads_to_a_thing_and_back() {
        for (word, key) in MAKES {
            assert!(with(word).next().is_some(), "no design has {word}");
            assert!(crate::library::group_of(key).is_some(), "{key} is not in the Library");
            assert!(word_of(key).is_some());
        }
        assert_eq!(word_of("add-tray"), None);
    }

    #[test]
    fn only_web_pages_are_opened() {
        for bad in ["http://a.example", "file:///C:/x.exe", "calc.exe", "https://a.example/ -x", ""] {
            assert!(crate::app::open_page(bad).is_err(), "{bad}");
        }
    }
}
