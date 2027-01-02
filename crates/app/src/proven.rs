//! Proven designs: real machines and holders that somebody printed, to look
//! at before making something of the same kind. Only facts and links are
//! here; the designs belong to their makers.

use eframe::egui::{self, Align2, Rect, RichText, Stroke, Ui, Vec2, pos2};
use egui_phosphor::regular as icon;
use gp_kernel::examples::{self, Example, Proof};

use crate::app::{App, ToastKind};
use crate::i18n::{tr, trf};
use crate::previews::{self, Look, Of};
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
}

impl State {
    /// Open one design, whatever was chosen before.
    pub fn show(&mut self, name: &'static str) {
        *self = State { open: Some(name), ..State::default() };
    }

    #[cfg(test)]
    pub fn shown(&self) -> Option<&'static str> {
        self.open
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
pub fn found(ui: &mut Ui, skin: &Skin, designs: &[&'static Example], wanted: bool) -> Option<&'static str> {
    if designs.is_empty() {
        return None;
    }
    ui.add_space(6.0);
    ui.label(RichText::new(trf("proven-found", &[&designs.len()])).color(skin.muted).small());
    let mut picked = None;
    for e in designs.iter().take(8) {
        let what = Of::Web(if wanted { &e.picture } else { "" });
        if previews::row(ui, skin, what, icon::SEAL_CHECK, &format!("{} · {}", e.name, e.maker), false, about(e)).clicked() {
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

/// The page in the Library: the designs as cards, or one of them. Gives back
/// a thing whose form is asked for.
pub fn page(app: &mut App, ui: &mut Ui, height: f32) -> Option<&'static str> {
    let skin = app.skin.clone();
    let wanted = app.settings.design_pictures;
    let state = &mut app.library.proven;
    if let Some(e) = state.open.and_then(|name| examples::library().iter().find(|e| e.name == name)) {
        return one(app, ui, &skin, e, height);
    }
    ui.add(egui::Label::new(RichText::new(tr("proven-about")).weak().small()).wrap());
    ui.horizontal_wrapped(|ui| {
        let wide = ((ui.available_width() - 24.0) / 2.0).clamp(90.0, 190.0);
        filter(ui, "proven-category", "proven-kind", "proven-all-kinds", wide, &mut state.category, &once("proven-kind", examples::library().iter().map(|e| e.category.as_str())));
        filter(ui, "proven-word", "proven-part", "proven-all-parts", wide, &mut state.word, &once("proven-part", examples::library().iter().flat_map(|e| e.mechanisms.iter().map(String::as_str))));
    });
    crate::ui::checkbox(ui, &mut state.only_others, tr("proven-only-others")).on_hover_text(tr("proven-only-others-hint"));
    crate::ui::checkbox(ui, &mut app.settings.design_pictures, tr("proven-pictures")).on_hover_text(tr("proven-pictures-hint"));
    let list = chosen(state);
    let room = (height - 122.0).max(110.0);
    let mut picked = None;
    egui::ScrollArea::vertical().id_salt("proven-list").max_height(room).auto_shrink([false, true]).show(ui, |ui| {
        let gap = 8.0;
        let columns = ((ui.available_width() + gap) / (CARD.x + gap)).floor().max(1.0) as usize;
        egui::Grid::new("proven-cards").num_columns(columns).spacing([gap, gap]).show(ui, |ui| {
            for (i, e) in list.iter().enumerate() {
                if card(ui, &skin, e, wanted) {
                    picked = Some(e.name.as_str());
                }
                if i % columns == columns - 1 {
                    ui.end_row();
                }
            }
        });
        if list.is_empty() {
            ui.label(RichText::new(tr("cmd-none")).weak());
        }
        crate::access::follow(ui);
    });
    if picked.is_some() {
        state.open = picked;
    }
    None
}

const CARD: Vec2 = Vec2::new(198.0, 160.0);

fn about(e: &Example) -> &str {
    if crate::i18n::language() == "ru" { &e.about_ru } else { &e.about }
}

/// The mechanisms of a design that the Library can make.
fn keys(e: &Example) -> Vec<&'static str> {
    let mut keys: Vec<&'static str> = MAKES.iter().filter(|m| e.mechanisms.iter().any(|x| x == m.0)).map(|m| m.1).collect();
    keys.dedup();
    keys
}

/// The picture of a design. Where its maker gives none, ours of a mechanism
/// in it, and that is said.
fn picture(ui: &Ui, skin: &Skin, rect: Rect, e: &Example, wanted: bool, fill: bool) {
    ui.painter().rect_filled(rect, skin.corner(), skin.input);
    let look = if wanted { previews::of(ui.ctx(), Of::Web(&e.picture)) } else { Look::Nothing };
    match &look {
        Look::Ready(found) => previews::paint(ui, rect, found, fill),
        Look::Coming => previews::empty(ui, skin, rect, &look, icon::IMAGE),
        Look::Nothing => {
            // Nearly everything has gears: what else there is says more.
            let keys = keys(e);
            let key = keys.iter().find(|k| **k != "add-gear").or(keys.first());
            if !key.is_some_and(|key| crate::library_pictures::draw(ui, rect.shrink(6.0), key)) {
                previews::empty(ui, skin, rect, &look, icon::SEAL_CHECK);
            }
        }
    }
    if matches!(look, Look::Nothing) {
        ui.painter().text(rect.left_bottom() + Vec2::new(6.0, -4.0), Align2::LEFT_BOTTOM, tr("proven-sketch"), skin.font(skin.small_size()), skin.muted);
    }
}

/// One design as a card: its picture over its name and its maker.
fn card(ui: &mut Ui, skin: &Skin, e: &Example, wanted: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(CARD, egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} · {}", e.name, e.maker)));
    if ui.is_rect_visible(rect) {
        let hot = response.hovered() || response.has_focus();
        let edge = Stroke::new(skin.line, if hot { skin.accent } else { skin.border });
        ui.painter().rect(rect.shrink(1.0), skin.corner(), if hot { skin.hover } else { skin.elevated }, edge, egui::StrokeKind::Inside);
        let over = Rect::from_min_size(rect.min + Vec2::splat(3.0), Vec2::new(rect.width() - 6.0, 114.0));
        picture(ui, skin, over, e, wanted, true);
        let line = |text: RichText, y: f32, ink| {
            let text = egui::WidgetText::from(text).into_galley(ui, Some(egui::TextWrapMode::Truncate), rect.width() - 16.0, egui::TextStyle::Button);
            ui.painter().galley(pos2(rect.left() + 8.0, y), text, ink);
        };
        line(RichText::new(&e.name), over.bottom() + 4.0, skin.text);
        let mark = if e.proof == Proof::Others { format!("{}  ", icon::SEAL_CHECK) } else { String::new() };
        line(RichText::new(format!("{mark}{}", e.maker)).small(), over.bottom() + 23.0, skin.muted);
    }
    response.on_hover_text(about(e)).clicked()
}

/// One design with all that is known of it.
fn one(app: &mut App, ui: &mut Ui, skin: &Skin, e: &'static Example, height: f32) -> Option<&'static str> {
    let (mut make, mut visit) = (None, None);
    if ui.button(format!("{}  {}", icon::ARROW_LEFT, tr("proven-back"))).clicked() {
        app.library.proven.open = None;
    }
    let wanted = app.settings.design_pictures;
    egui::ScrollArea::vertical().id_salt(("proven-one", &e.name)).max_height((height - 34.0).max(110.0)).auto_shrink([false, true]).show(ui, |ui| {
        let text = |ui: &mut Ui, t: RichText| ui.add(egui::Label::new(t).wrap());
        text(ui, RichText::new(format!("{} · {}", e.name, e.maker)).strong());
        let wide = ui.available_width() - 8.0;
        let (rect, seen) = ui.allocate_exact_size(Vec2::new(wide, wide * 0.6), egui::Sense::hover());
        seen.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &e.name));
        picture(ui, skin, rect, e, wanted, false);
        if wanted && !e.picture.is_empty() {
            let page = if e.picture_page.is_empty() { &e.url } else { &e.picture_page };
            text(ui, RichText::new(trf("proven-picture-from", &[&e.maker, &host(page)])).weak().small());
        }
        text(ui, RichText::new(about(e)));
        text(ui, badge(skin, e.proof));
        text(ui, RichText::new(if crate::i18n::language() == "ru" { &e.evidence_ru } else { &e.evidence }).weak().small());
        let licence = if e.licence.is_empty() { tr("proven-licence-unknown") } else { trf("proven-licence", &[&e.licence]) };
        text(ui, RichText::new(licence).weak().small());
        ui.horizontal_wrapped(|ui| {
            for (name, address) in [("proven-open", &e.url), ("proven-evidence", &e.evidence_url)] {
                if ui.button(format!("{}  {}", icon::ARROW_SQUARE_OUT, tr(name))).on_hover_text(address).clicked() {
                    visit = Some(address.as_str());
                }
            }
        });
        let keys = keys(e);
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
        crate::access::follow(ui);
    });
    if let Some(address) = visit {
        if let Err(e) = crate::app::open_page(address) {
            app.toast(trf("proven-no-browser", &[&address, &e]), ToastKind::Bad);
        }
    }
    make
}

/// The site of an address, as people know it.
fn host(address: &str) -> &str {
    let name = address.trim_start_matches("https://").split('/').next().unwrap_or_default();
    name.trim_start_matches("www.")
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
            for address in [&e.picture, &e.picture_page] {
                assert!(address.is_empty() || address.starts_with("https://") && address.is_ascii() && !address.contains(char::is_whitespace), "{address}");
            }
            assert!(e.picture_page.is_empty() || !e.picture.is_empty() && host(&e.picture_page).contains('.'), "{}", e.name);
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
