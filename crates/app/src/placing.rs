//! What a form is about to make, handled right in the views: it is dragged
//! to its place, and made larger or smaller with its cube or with Shift and
//! the wheel. It is its numbers that change, so what has to fit something
//! else stays: walls, shaft holes, gaps.

use eframe::egui::{self, Pos2, Rect, Stroke, Ui, Vec2};
use gp_kernel::fasteners::{FastenerKind, FastenerSpec};
use gp_kernel::glam::DVec3;
use serde_json::json;

use crate::app::{App, GearDialog, Mode, Tool};
use crate::camera::{Camera, ray_plane};
use crate::forms::{Body, Form};
use crate::forms_table::{Ctl, Field, Values};
use crate::i18n::{tr, trf};
use crate::viewport::fmt_mm;

/// One notch of the wheel, and what a drag snaps to.
const STEP: f64 = 0.05;
const RANGE: (f64, f64) = (0.1, 20.0);

#[derive(Clone, Copy, PartialEq)]
pub enum Spot {
    Body,
    Cube,
}

/// The numbers of a form that a size is made of.
#[derive(Clone, PartialEq)]
enum Numbers {
    Fields(Values),
    Gear(GearDialog),
    Fastener(FastenerSpec),
}

/// How much larger a form's numbers were made, and from which.
pub struct Sized {
    first: Numbers,
    times: f64,
    made: Numbers,
}

pub struct Hold {
    spot: Spot,
    from: Pos2,
    /// The point it is held by, and the way the plane looks it moves on.
    point: DVec3,
    normal: DVec3,
    at: [f64; 3],
    times: f64,
    /// Where it reached when the drag began.
    reach: (DVec3, DVec3),
}

/// Numbers that are about something else than the item's own size: what
/// goes through it, what it is printed with, how much room is left.
fn stays(f: &Field) -> bool {
    const FITS: &[&str] = &[
        "label-wall", "form-wall-around", "form-clip-wall", "form-cup-wall", "form-print-wall", "gear-bore", "gear-flat", "form-on-shaft", "form-spool-bore", "form-shaft", "form-shaft-first", "form-shaft-second", "form-pin", "form-pin-room", "form-roller", "form-cord", "form-belt-width", "form-belt-pitch",
        "form-plug-gap", "form-light-strip", "form-groove-room", "form-lid-rim", "form-web", "form-face-frame",
        "form-magnet-wide", "form-magnet-high", "form-pin-wide", "form-seal", "form-bins-gap", "form-drawer-gap",
        "form-pipe", "form-pipe-second", "form-lining", "form-clamp-gap", "form-around-pipe",
        "form-hose", "form-hose-out", "form-hose-second", "form-hose-inside", "form-hose-second-inside", "form-hose-third-inside", "form-barb-grip", "form-cuff",
        "form-motor-shaft", "form-output-shaft", "form-shaft-room", "form-beside-wheel",
        "form-tool-room", "form-pocket-depth", "form-fingers", "form-tray-border", "form-tray-floor",
    ];
    FITS.contains(&f.label)
}

fn numbers(form: &Form) -> Option<Numbers> {
    match &form.body {
        Body::Fields(_, v) => Some(Numbers::Fields(v.clone())),
        Body::Gear(d) => Some(Numbers::Gear(d.clone())),
        Body::Fastener(s) => Some(Numbers::Fastener(s.clone())),
        _ => None,
    }
}

fn set(form: &mut Form, to: Numbers) {
    match (&mut form.body, to) {
        (Body::Fields(_, v), Numbers::Fields(to)) => *v = to,
        (Body::Gear(d), Numbers::Gear(to)) => *d = to,
        (Body::Fastener(s), Numbers::Fastener(to)) => *s = to,
        _ => {}
    }
}

fn round(v: f64, step: f64) -> f64 {
    ((v / step).round() * step * 1e6).round() / 1e6
}

/// The fields that say how large it is.
fn sizes(form: &Form) -> Vec<(&'static str, f64, (f64, f64))> {
    let Body::Fields(spec, v) = &form.body else { return Vec::new() };
    spec.fields
        .iter()
        .filter(|f| spec.shows(f, v) && !stays(f))
        .filter_map(|f| match f.ctl {
            Ctl::Mm(lo, hi) => Some((f.name, v.get(f.name)?.as_f64().filter(|n| *n > 0.0)?, (lo, hi))),
            _ => None,
        })
        .collect()
}

/// Whether it can be made larger at all. Some have one size, or a size that
/// is counted in tiles or teeth.
pub fn possible(form: &Form) -> bool {
    form.has_place() && match &form.body {
        Body::Gear(_) | Body::Fastener(_) => true,
        Body::Fields(..) => !sizes(form).is_empty(),
        _ => false,
    }
}

/// How much larger it is than it was at first.
fn times(form: &Form) -> f64 {
    // Numbers typed since are a new beginning.
    form.sized.as_ref().filter(|s| numbers(form).as_ref() == Some(&s.made)).map_or(1.0, |s| s.times)
}

/// Make it `to` times as large as it was at first. A size that cannot be
/// made is not taken.
fn resize(app: &App, form: &mut Form, to: f64) -> bool {
    if !possible(form) {
        return false;
    }
    let Some(now) = numbers(form) else { return false };
    // Before it is taken: that is where the size is kept.
    let (was, to) = (times(form), to.clamp(RANGE.0, RANGE.1));
    let first = match form.sized.take() {
        Some(s) if s.made == now => s.first,
        _ => now.clone(),
    };
    let mut inside = true;
    set(form, first.clone());
    let made = match &first {
        _ if to == 1.0 => first.clone(),
        Numbers::Gear(d) => {
            let mut d = d.clone();
            let module = round(d.spec.module * to, 0.05).max(0.05);
            d.spec = d.spec.scaled(module / d.spec.module);
            (d.spec.module, d.spec.thickness) = (module, round(d.spec.thickness, 0.1));
            Numbers::Gear(d)
        }
        Numbers::Fastener(s) => Numbers::Fastener(s.scaled(to)),
        Numbers::Fields(v) => {
            let mut v = v.clone();
            for (name, was, (lo, hi)) in sizes(form) {
                let new = was * to;
                let new = round(new, if new < 5.0 { 0.01 } else { 0.1 });
                // One size held back while the others go on would change
                // what it looks like: the last size that keeps it stays.
                inside &= (lo..=hi).contains(&new);
                v.insert(name.into(), json!(new.clamp(lo, hi)));
            }
            Numbers::Fields(v)
        }
    };
    let blocked = form.wrong(app).is_some();
    set(form, made.clone());
    let small = |d: &GearDialog| to >= 1.0 || crate::stretch::small_enough(&d.spec) && (!d.pairs() || crate::stretch::small_enough(&d.mate()));
    let fits = inside && (blocked || form.wrong(app).is_none()) && if let Numbers::Gear(d) = &made { small(d) } else { true };
    if fits {
        form.sized = Some(Sized { first, times: to, made });
    } else {
        set(form, now.clone());
        form.sized = Some(Sized { first, times: was, made: now });
    }
    fits
}

/// "Times as large" under the place in the form.
pub fn size_row(app: &App, ui: &mut Ui, form: &mut Form) {
    if !possible(form) {
        return;
    }
    let mut to = times(form);
    crate::forms::row(ui, &tr("form-times"), Some(&tr("form-times-hint")), |ui| {
        if ui.add(crate::number::plain(&mut to).speed(0.01).range(RANGE.0..=RANGE.1).max_decimals(2).prefix("× ")).changed() {
            resize(app, form, to);
        }
    });
}

fn corners((lo, hi): (DVec3, DVec3)) -> [DVec3; 8] {
    std::array::from_fn(|i| DVec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z }))
}

/// The cube stands off the corner that is nearest to the top right.
fn cube_at(cam: &Camera, rect: Rect, reach: (DVec3, DVec3)) -> Option<Pos2> {
    let inside = rect.shrink(12.0);
    // Clamping to a rectangle turned inside out would panic.
    if !inside.is_positive() {
        return None;
    }
    corners(reach).into_iter().filter_map(|c| cam.project(rect, c)).max_by(|a, b| (a.x - a.y).total_cmp(&(b.x - b.y))).map(|p| inside.clamp(p + Vec2::new(10.0, -10.0)))
}

/// Where a ray goes into a box.
fn into_box(o: DVec3, d: DVec3, (lo, hi): (DVec3, DVec3)) -> Option<f64> {
    let (a, b) = ((lo - o) / d, (hi - o) / d);
    let (near, far) = (a.min(b).max_element(), a.max(b).min_element());
    (near <= far && far > 0.0).then_some(near.max(0.0))
}

/// What of the new item is under a point of the screen, and where in the
/// world. Parts in front of it are left to be clicked.
fn aim(app: &App, form: &Form, rect: Rect, index: usize, at: Pos2) -> Option<(Spot, DVec3)> {
    let (reach, _) = form.reach(app)?;
    let cam = &app.views[index];
    if possible(form) && cube_at(cam, rect, reach)?.distance(at) < 11.0 {
        return Some((Spot::Cube, (reach.0 + reach.1) / 2.0));
    }
    let (o, d) = cam.ray(rect, at);
    let d = d.normalize_or(DVec3::Z);
    let near = into_box(o, d, reach)?;
    let hit = o + d * near;
    let hidden = app.scene.pick(&app.doc, o, d, false).is_some_and(|(_, p)| (p - o).dot(d) < near - 1e-6);
    (!hidden).then_some((Spot::Body, hit))
}

/// The pointer in a view while a form is open. Says whether it is on the
/// new item, so that nothing else takes the click.
pub fn tools(app: &mut App, ui: &Ui, rect: Rect, index: usize, response: &egui::Response, at: Pos2) -> bool {
    let busy = app.mode != Mode::Object || app.tool != Tool::Select || app.handle_drag.is_some() || app.select_drag.is_some() || app.drag.is_some() || app.orbiting;
    let Some(mut form) = app.form.take() else { return false };
    let primary = egui::PointerButton::Primary;
    let free = ui.input(|i| i.modifiers.command);
    if form.hold.is_some() && !ui.input(|i| i.pointer.primary_down()) {
        form.hold = None;
    }
    if let Some(spot) = form.hold.as_ref().map(|h| h.spot) {
        form.over = Some((index, spot));
        drag(app, &mut form, rect, index, at, free);
    } else {
        form.over = if busy { None } else { aim(app, &form, rect, index, at).map(|a| (index, a.0)) };
        // Where the button went down, not where the pointer is by now.
        let from = ui.input(|i| i.pointer.press_origin()).unwrap_or(at);
        if form.over.is_some() || (!busy && response.drag_started_by(primary)) {
            if response.drag_started_by(primary) {
                if let Some((spot, point)) = aim(app, &form, rect, index, from) {
                    begin(app, &mut form, index, spot, from, point);
                    form.over = Some((index, spot));
                    drag(app, &mut form, rect, index, at, free);
                }
            }
            let turned: f32 = ui.input(|i| {
                i.events.iter().map(|e| match e {
                    // Some systems turn the wheel sideways while Shift is held.
                    egui::Event::MouseWheel { unit, delta, modifiers, .. } if modifiers.shift => (delta.x + delta.y) / if *unit == egui::MouseWheelUnit::Point { 40.0 } else { 1.0 },
                    _ => 0.0,
                }).sum()
            });
            if turned != 0.0 && form.over.is_some() {
                let to = times(&form) + STEP * f64::from(turned);
                resize(app, &mut form, if turned.fract() == 0.0 { round(to, STEP) } else { to });
            }
        }
    }
    let spot = form.hold.as_ref().map(|h| h.spot).or(form.over.map(|o| o.1));
    if let Some(spot) = spot {
        ui.ctx().set_cursor_icon(match (spot, form.hold.is_some()) {
            (Spot::Cube, _) => egui::CursorIcon::ResizeNeSw,
            (Spot::Body, true) => egui::CursorIcon::Grabbing,
            (Spot::Body, false) => egui::CursorIcon::Grab,
        });
    }
    app.form = Some(form);
    spot.is_some()
}

fn begin(app: &App, form: &mut Form, index: usize, spot: Spot, from: Pos2, point: DVec3) {
    let Some((reach, _)) = form.reach(app) else { return };
    // Along the floor, unless that is seen from the side.
    let eye = app.views[index].to_eye().normalize_or(DVec3::Z);
    let normal = if eye.z.abs() > 0.25 {
        DVec3::Z
    } else if eye.x.abs() > eye.y.abs() {
        DVec3::X
    } else {
        DVec3::Y
    };
    form.hold = Some(Hold { spot, from, point, normal, at: form.at, times: times(form), reach });
}

fn drag(app: &App, form: &mut Form, rect: Rect, index: usize, at: Pos2, free: bool) {
    let Some(hold) = &form.hold else { return };
    match hold.spot {
        Spot::Cube => {
            let way = at - hold.from;
            let to = hold.times * f64::from((way.x - way.y) / 160.0).exp();
            let to = if free { to } else { round(to, STEP) };
            if to != times(form) {
                resize(app, form, to);
            }
        }
        Spot::Body => {
            let cam = &app.views[index];
            let on = |p: Pos2| {
                let (o, d) = cam.ray(rect, p);
                ray_plane(o, d, hold.point, hold.normal)
            };
            let (Some(a), Some(b)) = (on(hold.from), on(at)) else { return };
            let way = b - a;
            // Far off, near the horizon, the floor runs away.
            if way.length() > cam.distance * 4.0 {
                return;
            }
            form.at = std::array::from_fn(|i| if hold.normal[i] != 0.0 || way[i].abs() < 1e-9 { hold.at[i] } else { round(app.snap(hold.at[i] + way[i], free), 0.01) });
        }
    }
}

/// What is said at the pointer about its size.
fn size_words(form: &Form) -> String {
    let by = format!("× {:.2}", times(form));
    match &form.body {
        Body::Gear(d) => format!("{by} · {}", trf("stretch-module", &[&d.spec.module])),
        Body::Fastener(s) => match s.kind {
            FastenerKind::Bolt { length, .. } => format!("{} × {length}", s.size.name()),
            _ => s.size.name().to_owned(),
        },
        _ => by,
    }
}

pub fn overlay(app: &App, painter: &egui::Painter, rect: Rect, index: usize) {
    let Some(form) = app.form.as_ref().filter(|_| app.mode == Mode::Object && app.tool == Tool::Select) else { return };
    let Some((reach, fresh)) = form.reach(app) else { return };
    let (cam, skin) = (&app.views[index], &app.skin);
    let over = form.over.filter(|o| o.0 == index).map(|o| o.1);
    // While it is dragged a frame shows at once where it will be.
    let reach = match &form.hold {
        Some(hold) if hold.spot == Spot::Cube && !fresh => {
            let (lo, hi) = hold.reach;
            let foot = DVec3::new((lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0, lo.z);
            let by = times(form) / hold.times;
            (foot + (lo - foot) * by, foot + (hi - foot) * by)
        }
        _ => reach,
    };
    if form.hold.is_some() || over.is_some() {
        let c = corners(reach);
        for (i, a) in c.iter().enumerate() {
            for bit in [1, 2, 4].into_iter().filter(|bit| i & bit == 0) {
                if let (Some(a), Some(b)) = (cam.project(rect, *a), cam.project(rect, c[i | bit])) {
                    painter.line_segment([a, b], Stroke::new(1.0, skin.accent_2));
                }
            }
        }
    }
    if possible(form) {
        if let Some(p) = cube_at(cam, rect, reach) {
            let lit = over == Some(Spot::Cube);
            crate::viewport::cube(painter, skin, p, if lit { 7.5 } else { 5.5 }, if lit { skin.lit(skin.accent_2, 0.35) } else { skin.accent_2 });
        }
    }
    let Some((_, at)) = app.typing.at.filter(|t| t.0 == index && over.is_some()) else { return };
    let mut lines = Vec::new();
    let spot = form.hold.as_ref().map(|h| h.spot);
    if spot == Some(Spot::Body) {
        lines.push(format!("X {}   Y {}   Z {}", fmt_mm(form.at[0]), fmt_mm(form.at[1]), fmt_mm(form.at[2])));
    } else {
        if possible(form) {
            lines.push(size_words(form));
        }
        if fresh {
            let size = reach.1 - reach.0;
            lines.push([size.x, size.y, size.z].map(fmt_mm).join(" × ").replace(" mm ×", " ×"));
        }
    }
    if spot.is_none() {
        lines.push(tr(match (possible(form), over) {
            (false, _) => "place-one-size",
            (_, Some(Spot::Cube)) => "place-cube",
            _ => "place-how",
        }));
    }
    let text = painter.layout_no_wrap(lines.join("\n"), skin.digits(), skin.text);
    let size = text.size() + Vec2::new(10.0, 4.0);
    // Beside the pointer, and wholly in the view.
    let mut min = at + Vec2::new(18.0, 14.0);
    if min.x + size.x > rect.right() - 4.0 {
        min.x = at.x - 12.0 - size.x;
    }
    min.x = min.x.max(rect.left() + 4.0);
    min.y = min.y.min(rect.bottom() - 4.0 - size.y);
    crate::viewport::label_box(painter, skin, Rect::from_min_size(min, size), text);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready(app: &mut App) {
        for _ in 0..2000 {
            crate::forms::tick(app);
            if app.form.as_ref().is_some_and(|f| f.reach(app).is_some_and(|r| r.1) || f.wrong(app).is_some() || f.failed().is_some()) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("the form never got an answer");
    }

    #[test]
    fn a_new_gear_is_dragged_and_scaled_by_its_numbers() {
        let (mut app, _) = crate::command::tests::app("placing-gear");
        app.settings.four_views = false;
        app.build_parts();
        crate::forms::open(&mut app, "add-gear");
        ready(&mut app);
        let mut form = app.form.take().unwrap();
        assert!(resize(&app, &mut form, 1.5));
        let Body::Gear(d) = &form.body else { panic!() };
        assert!(d.spec.module == 3.0 && d.spec.thickness == 12.0 && d.spec.bore == 5.0 && d.spec.teeth == 20);
        // Back at the first size the numbers are the first ones.
        assert!(resize(&app, &mut form, 1.0));
        let Body::Gear(d) = &form.body else { panic!() };
        assert!(d.spec.module == 2.0 && d.spec.thickness == 8.0);
        // Not so small that the hole for the shaft is gone.
        assert!(!resize(&app, &mut form, 0.1));
        assert!(times(&form) == 1.0 && form.wrong(&app).is_none());

        // Taken by its middle in the first view, it follows the pointer.
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::splat(700.0));
        app.view_rects[0] = rect;
        let (lo, hi) = form.reach(&app).unwrap().0;
        let from = app.views[0].project(rect, (lo + hi) / 2.0).unwrap();
        let (spot, point) = aim(&app, &form, rect, 0, from).unwrap();
        assert!(spot == Spot::Body);
        let was = form.at;
        begin(&app, &mut form, 0, spot, from, point);
        let to = app.views[0].project(rect, point + DVec3::new(20.0, -10.0, 0.0)).unwrap();
        drag(&app, &mut form, rect, 0, to, true);
        assert!((form.at[0] - was[0] - 20.0).abs() < 0.05 && (form.at[1] - was[1] + 10.0).abs() < 0.05 && form.at[2] == was[2], "{:?}", form.at);
        form.hold = None;
        // And its cube makes it larger.
        let cube = cube_at(&app.views[0], rect, form.reach(&app).unwrap().0).unwrap();
        let (spot, point) = aim(&app, &form, rect, 0, cube).unwrap();
        assert!(spot == Spot::Cube);
        begin(&app, &mut form, 0, spot, cube, point);
        drag(&app, &mut form, rect, 0, cube + Vec2::new(30.0, -30.0), false);
        assert!(times(&form) > 1.3);
    }

    #[test]
    fn everything_that_can_be_scaled_can_also_be_made_then() {
        let (mut app, _) = crate::command::tests::app("placing-all");
        app.build_parts();
        let mut bad = Vec::new();
        let mut scaled = 0;
        for spec in crate::forms_table::SPECS.iter().filter(|s| s.does == crate::forms_table::Does::Adds) {
            crate::forms::open(&mut app, spec.key);
            let Some(mut form) = app.form.take() else { continue };
            if form.wrong(&app).is_some() || !possible(&form) {
                continue;
            }
            let before = sizes(&form);
            if !resize(&app, &mut form, 1.25) {
                bad.push(format!("{}: refused", spec.key));
                continue;
            }
            scaled += 1;
            let after = sizes(&form);
            if before.iter().zip(&after).all(|(a, b)| a.1 == b.1) {
                bad.push(format!("{}: no number changed", spec.key));
            }
            app.form = Some(form);
            ready(&mut app);
            if let Some(why) = app.form.as_ref().and_then(crate::forms::Form::failed) {
                bad.push(format!("{}: {why}", spec.key));
            }
        }
        app.form = None;
        assert!(scaled > 40 && bad.is_empty(), "{scaled} scaled; {bad:#?}");
    }
}
