//! Fits in the window: a list of kinds of fit with the gap each has on this
//! printer, beside a number that can be typed instead.

use eframe::egui::{self, RichText, Ui};
use egui_phosphor::regular as icon;
use gp_kernel::fits::{self, By, Conditions, Fit, Kind, Place, State};
use gp_kernel::gears::GearSpec;
use gp_kernel::scene::{Id, Part};
use serde_json::json;

use crate::app::App;
use crate::i18n::{tr, trf};

pub fn name(fit: Fit) -> String {
    tr(&format!("fit-{}", fit.id().replace('_', "-")))
}

/// What a place is called: the teeth, the shaft hole.
pub fn place_name(kind: Kind) -> String {
    tr(&format!("place-{}", kind.id().replace('_', "-")))
}

/// Two decimals, or three where the third says something.
pub fn mm(gap: f64) -> String {
    let short = format!("{gap:.2}");
    if (gap - short.parse::<f64>().unwrap_or(gap)).abs() < 1e-6 { short } else { format!("{gap:.3}") }
}

/// The list of fits. `now` is what is chosen, or the words for no choice.
fn list(ui: &mut Ui, salt: impl egui::AsIdSalt, spoken: &str, now: Result<Fit, String>, wide: f32, gap_of: impl Fn(Fit) -> f64) -> Option<Fit> {
    let mut chosen = None;
    let shown = now.clone().map_or_else(|words| words, name);
    let box_ = egui::ComboBox::from_id_salt(salt).width(wide).truncate().selected_text(shown).show_ui(ui, |ui| {
        for fit in Fit::ALL {
            let line = crate::measure!("{}   {} mm", name(fit), mm(gap_of(fit)));
            let hint = tr(&format!("fit-{}-use", fit.id().replace('_', "-")));
            if ui.selectable_label(now == Ok(fit), line).on_hover_text(hint).clicked() {
                chosen = Some(fit);
            }
        }
    });
    box_.response.on_hover_text(tr("fit-list-hint")).accessible_name(trf("fit-of", &[&spoken]));
    chosen
}

/// The control of a gap in a form: the kind of fit and the number. A typed
/// number is nobody's fit; a chosen fit follows the printer.
pub fn gap(app: &App, ui: &mut Ui, key: &str, name: &str, value: &mut f64, fit: &mut Option<Fit>, material: Option<&str>, range: (f64, f64)) {
    gap_around(app, ui, key, name, value, fit, (None, material), range);
}

/// The same for a hole around something bought: its diameter, when it is
/// round, and the material of the part with the hole.
#[allow(clippy::too_many_arguments)]
pub fn gap_around(app: &App, ui: &mut Ui, key: &str, name: &str, value: &mut f64, fit: &mut Option<Fit>, (bought, material): (Option<f64>, Option<&str>), range: (f64, f64)) {
    let gap_of = |f: Fit| follow_around(app, f, bought, material, range);
    let own = fit.ok_or_else(|| tr("fit-own"));
    let wide = (ui.available_width() - 84.0).clamp(70.0, 150.0);
    if let Some(new) = list(ui, (key, "fit"), name, own, wide, gap_of) {
        *fit = Some(new);
        *value = gap_of(new);
    }
    let field = ui.add(crate::number::mm(value).speed(0.01).range(range.0..=range.1).max_decimals(3).suffix(crate::i18n::units(" mm")));
    if field.on_hover_text(tr("fit-number-hint")).changed() {
        *fit = None;
    }
}

/// The number a chosen fit has on this printer now.
pub fn follow(app: &App, fit: Fit, material: Option<&str>, range: (f64, f64)) -> f64 {
    follow_around(app, fit, None, material, range)
}

/// The same around something bought.
pub fn follow_around(app: &App, fit: Fit, bought: Option<f64>, material: Option<&str>, range: (f64, f64)) -> f64 {
    let c = app.settings.print.conditions().for_part(material);
    bought.map_or_else(|| fits::gap(fit, &c), |d| fits::gap_around_bought(fit, d, &c)).clamp(range.0, range.1)
}

fn teeth_gap(c: &Conditions, fit: Fit, module: f64) -> f64 {
    fits::teeth_gap(fit, module, c)
}

/// The play a new gear starts with.
pub fn usual_backlash(app: &App, module: f64) -> f64 {
    2.0 * teeth_gap(&app.settings.print.conditions(), Fit::Snug, module)
}

/// A chosen fit goes along with the size of the teeth and the printer.
pub fn follow_teeth(app: &App, d: &mut crate::app::GearDialog) {
    if let Some(fit) = d.teeth_fit {
        d.spec.backlash = 2.0 * teeth_gap(&app.settings.print.conditions(), fit, d.spec.module);
    }
}

/// The fit of the teeth in the form of a new gear.
pub fn teeth(app: &App, ui: &mut Ui, d: &mut crate::app::GearDialog) {
    follow_teeth(app, d);
    let c = app.settings.print.conditions();
    let now = d.teeth_fit;
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("gear-teeth-fit")).on_hover_text(tr("fit-teeth-hint"));
        let module = d.spec.module;
        if let Some(fit) = list(ui, "teeth-fit", &tr("place-teeth"), now.ok_or_else(|| tr("fit-own")), 130.0, |f| teeth_gap(&c, f, module)) {
            d.teeth_fit = Some(fit);
            d.spec.backlash = 2.0 * teeth_gap(&c, fit, module);
        }
        ui.label(RichText::new(trf("fit-each-side", &[&mm(d.spec.backlash / 2.0)])).weak());
    });
}

/// The room a shaft that is not round gets when nobody says otherwise: it
/// goes in by hand and does not rattle.
pub fn usual_shaft_gap(size: f64, c: &Conditions) -> f64 {
    fits::gap_around_bought(Fit::Snug, size, c)
}

/// How the gear of a new gear's form sits on its shaft.
pub fn shaft(app: &App, ui: &mut Ui, spec: &mut GearSpec, fit: &mut Option<Fit>) {
    let c = app.settings.print.conditions();
    let size = spec.bore;
    let gap_of = |f: Fit| fits::gap_around_bought(f, size, &c);
    // A chosen fit goes along with the shaft and the printer.
    if let Some(f) = *fit {
        spec.shaft.clearance = gap_of(f);
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("gear-shaft-fit")).on_hover_text(tr("fit-shaft-list-hint"));
        if let Some(new) = list(ui, "shaft-fit", &tr("place-bore"), fit.ok_or_else(|| tr("fit-as-drawn")), 130.0, gap_of) {
            *fit = Some(new);
            spec.shaft.clearance = gap_of(new);
        }
        if fit.is_some() {
            ui.label(RichText::new(trf("fit-each-side", &[&mm(spec.shaft.clearance)])).weak());
        }
    });
}

/// The places of the selected part, worked out again only when the part or
/// the printer is another.
#[derive(Default)]
pub struct Cache {
    about: Option<(Part, Conditions)>,
    places: Vec<Place>,
}

/// Rows shown for one part before the rest is left to the Print panel.
const ROWS: usize = 6;

/// The fits of one part, under its sizes in Properties.
pub fn of_part(app: &mut App, ui: &mut Ui, id: Id) {
    let c = app.settings.print.conditions();
    let Some(part) = app.doc.part(id) else { return };
    if !app.fits.about.as_ref().is_some_and(|(p, was)| p == part && *was == c) {
        app.fits.places = fits::report(&app.doc, Some(&[id]), &c, &app.fonts);
        app.fits.about = Some((part.clone(), c.clone()));
    }
    let c = c.for_part(part.material.as_deref());
    // Ten equal screw holes are one row.
    let mut rows: Vec<Vec<Place>> = Vec::new();
    for p in &app.fits.places {
        let like = |q: &Place| q.kind == p.kind && q.fit == p.fit && q.by == p.by && q.gap == p.gap && q.inside == p.inside && q.adjustable == p.adjustable;
        match rows.iter_mut().find(|r| like(&r[0])) {
            Some(row) => row.push(p.clone()),
            None => rows.push(vec![p.clone()]),
        }
    }
    if rows.is_empty() {
        return;
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("fit-heading")).weak()).on_hover_text(tr("fit-heading-hint"));
        crate::ui::help_button(ui, "fits", &tr("fit-heading"));
    });
    let mut order = None;
    for (i, row) in rows.iter().take(ROWS).enumerate() {
        let p = &row[0];
        let title = if row.len() > 1 { format!("{} × {}", row.len(), place_name(p.kind)) } else { place_name(p.kind) };
        let ids: Vec<&str> = row.iter().map(|p| p.id.as_str()).collect();
        ui.horizontal_wrapped(|ui| {
            ui.label(&title);
            if p.kind == Kind::Bore {
                let shaft = held(ui, (id, i, "shaft"), p.inside.unwrap_or(0.0), |ui, v| {
                    let field = crate::number::mm(v).speed(0.1).range(0.0..=200.0).max_decimals(2).prefix("Ø ").suffix(crate::i18n::units(" mm"));
                    ui.add(field).on_hover_text(tr("fit-shaft-hint")).accessible_name(tr("fit-shaft"))
                });
                if let Some(d) = shaft.filter(|d| *d > 0.0) {
                    order = Some(json!({"places": ids, "shaft": d, "fit": p.fit.id()}));
                }
            }
            if p.state == State::Unknown {
                ui.add(egui::Label::new(RichText::new(tr("fit-shaft-unknown")).weak().small()).wrap());
                return;
            }
            let gap = p.gap.unwrap_or(0.0);
            if !p.adjustable {
                ui.label(crate::measure!("{} mm", mm(gap)));
                ui.label(RichText::new(icon::LOCK_SIMPLE).weak()).on_hover_text(why_not(p));
            } else {
                let now = match p.by {
                    By::Named => Ok(p.fit),
                    By::Usual => Err(tr("fit-not-chosen")),
                    By::Typed => Err(tr("fit-own")),
                };
                let fit = list(ui, (id, i, "fit"), &title, now, 110.0, |f| fits::wanted_at(&app.doc, p, f, &c));
                if let Some(fit) = fit {
                    order = Some(json!({"places": ids, "fit": fit.id()}));
                }
                let typed = held(ui, (id, i, "gap"), gap, |ui, v| ui.add(crate::number::mm(v).speed(0.01).range(0.0..=5.0).max_decimals(3).suffix(crate::i18n::units(" mm"))).on_hover_text(tr("fit-number-hint")).accessible_name(crate::access::of(&title, &tr("fit-gap"))));
                if let Some(v) = typed {
                    order = Some(json!({"places": ids, "gap": v}));
                }
            }
            if matches!(p.state, State::Tight | State::Roomy) {
                ui.label(RichText::new(icon::WARNING).color(app.skin.warning)).on_hover_text(trf("fit-needs", &[&mm(p.wanted)]));
            }
        });
    }
    if rows.len() > ROWS {
        ui.label(RichText::new(trf("fit-more-rows", &[&(rows.len() - ROWS)])).weak());
    }
    if let Some(args) = order {
        // The part stays selected; only its gap is another.
        let keep = app.selection.clone();
        app.run_command("apply_fits", args);
        app.selection = keep;
    }
}

/// A number that is only passed on once the hand is off it: some gaps take
/// a moment to be made again.
fn held(ui: &mut Ui, salt: impl egui::AsIdSalt, now: f64, show: impl FnOnce(&mut Ui, &mut f64) -> egui::Response) -> Option<f64> {
    let key = ui.scope_id().with(salt);
    let mut value = ui.data(|d| d.get_temp::<f64>(key)).unwrap_or(now);
    let r = show(ui, &mut value);
    if r.changed() {
        ui.data_mut(|d| d.insert_temp(key, value));
    }
    if r.dragged() || r.has_focus() {
        return None;
    }
    let done = ui.data_mut(|d| d.remove_temp::<f64>(key))?;
    ((done - now).abs() > 1e-9).then_some(done)
}

/// Why a gap cannot be set again.
pub fn why_not(p: &Place) -> String {
    tr(if p.changed { "fit-changed-since" } else { "fit-plain-solid" })
}
