//! Exact sizes while a shape is being drawn. The sizes stand at the pointer;
//! a digit starts typing into the lit one. A typed size stays as it is, and
//! the pointer goes on setting the others.

use eframe::egui::{self, Event, Key, Pos2, Rect, Stroke, Vec2};
use egui_phosphor::regular as icon;
use gp_kernel::glam::DVec3;
use gp_kernel::paths::Knot;
use gp_kernel::profile::Profile;

use crate::app::{App, Draft, Tool};
use crate::i18n::tr;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Size {
    Width,
    Depth,
    Diameter,
    Length,
    Angle,
    Height,
    Wall,
}

impl Size {
    const fn key(self) -> &'static str {
        match self {
            Self::Width => "label-width",
            Self::Depth => "label-depth",
            Self::Diameter => "label-diameter",
            Self::Length => "label-length",
            Self::Angle => "form-angle",
            Self::Height => "label-height",
            Self::Wall => "label-wall",
        }
    }

    pub const fn unit(self) -> &'static str {
        if matches!(self, Self::Angle) { "°" } else { " mm" }
    }

    fn read(self, text: &str) -> Option<f64> {
        let n = if self == Self::Angle { crate::number::number(text) } else { crate::number::length(text) }?;
        let fits = match self {
            Self::Angle => n.abs() <= 3600.0,
            Self::Wall => (0.0..=1000.0).contains(&n),
            _ => (0.01..=100_000.0).contains(&n),
        };
        fits.then_some(n)
    }
}

#[derive(Default)]
pub struct Typing {
    lit: Option<Size>,
    /// What has been typed into the lit size so far.
    text: String,
    /// Tab or Enter was pressed on something that is not a size.
    refused: bool,
    fixed: [Option<f64>; 7],
    /// The corner a base was drawn from, and which way it went.
    start: DVec3,
    way: [f64; 2],
    /// The view with the pointer, and where in it.
    pub at: Option<(usize, Pos2)>,
}

impl Typing {
    pub fn fixed(&self, size: Size) -> Option<f64> {
        self.fixed[size as usize]
    }

    /// The sizes typed so far belong to a corner that has been set.
    pub fn next_corner(&mut self) {
        *self = Self { at: self.at, ..Self::default() };
    }

    /// Where the next corner goes: the typed length and angle, the rest
    /// from the pointer.
    pub fn held(&self, last: DVec3, p: DVec3, step: f64) -> DVec3 {
        let (length, angle) = (self.fixed(Size::Length), self.fixed(Size::Angle).map(f64::to_radians));
        if length.is_none() && angle.is_none() {
            return p;
        }
        let d = p - last;
        let turn = angle.unwrap_or_else(|| d.y.atan2(d.x));
        let way = DVec3::new(turn.cos(), turn.sin(), 0.0);
        let length = length.unwrap_or_else(|| {
            let along = d.dot(way).max(0.0);
            if step > 0.0 { (along / step).round() * step } else { along }
        });
        last + way * length
    }

    /// The base is drawn: remember its corner. What is typed next is the
    /// side that was left out, or else the height.
    pub fn base_done(&mut self, start: DVec3, cur: DVec3) {
        let d = cur - start;
        self.start = start;
        self.way = [1f64.copysign(d.x), 1f64.copysign(d.y)];
        self.text.clear();
        self.lit = match (self.fixed(Size::Width), self.fixed(Size::Depth)) {
            (Some(_), None) => Some(Size::Depth),
            (None, Some(_)) => Some(Size::Width),
            _ => None,
        };
    }

    /// Alt is held: the pointer sets the wall now.
    pub fn light_wall(&mut self) {
        if self.text.is_empty() {
            self.lit = Some(Size::Wall);
        }
    }
}

/// The sizes of what is being drawn, in the order Tab takes them.
pub fn sizes(app: &App) -> &'static [Size] {
    use Size::{Angle, Depth, Diameter, Height, Length, Wall, Width};
    match &app.draft {
        Draft::None => &[],
        Draft::Footprint { .. } if crate::viewport::by_corners(app.tool) => &[Width, Depth],
        Draft::Footprint { .. } => &[Diameter],
        Draft::Points { pts, .. } if pts.is_empty() => &[],
        Draft::Points { .. } => &[Length, Angle],
        Draft::Pull { kind: Tool::Sphere, .. } => &[Diameter, Wall],
        Draft::Pull { profile: Profile::Rect { .. }, .. } | Draft::Pull { kind: Tool::Ellipsoid, .. } => &[Width, Depth, Height, Wall],
        Draft::Pull { profile: Profile::Ellipse { .. }, .. } => &[Diameter, Height, Wall],
        Draft::Pull { .. } => &[Height, Wall],
    }
}

/// What a size is called here. A box drawn from the front is as high as it
/// goes up in the view, and as deep as it is pulled.
pub fn name(app: &App, size: Size) -> &'static str {
    let upright = match &app.draft {
        Draft::Pull { kind, .. } => *kind,
        _ => app.tool,
    };
    let along = match size {
        Size::Width => DVec3::X,
        Size::Depth => DVec3::Y,
        Size::Height => DVec3::Z,
        _ => return size.key(),
    };
    if !matches!(upright, Tool::Box | Tool::Ellipsoid) {
        return size.key();
    }
    let v = (app.draft_turn * along).abs();
    if v.x > 0.5 { Size::Width } else if v.y > 0.5 { Size::Depth } else { Size::Height }.key()
}

/// The size that a digit is typed into.
fn lit(app: &App) -> Option<Size> {
    let all = sizes(app);
    let first = || if all.contains(&Size::Height) { Some(Size::Height) } else { all.first().copied() };
    app.typing.lit.filter(|s| all.contains(s)).or_else(first)
}

pub fn value(app: &App, size: Size) -> f64 {
    match &app.draft {
        Draft::None => 0.0,
        Draft::Footprint { start, cur } => {
            let d = *cur - *start;
            match size {
                Size::Width => d.x.abs(),
                Size::Depth => d.y.abs(),
                _ => d.length() * 2.0,
            }
        }
        Draft::Points { pts, cur } => {
            let d = *cur - pts.last().map_or(*cur, Knot::place);
            if size == Size::Angle { app.typing.fixed(Size::Angle).unwrap_or_else(|| d.y.atan2(d.x).to_degrees()) } else { d.length() }
        }
        Draft::Pull { profile, height, wall, .. } => match (size, profile) {
            (Size::Height, _) => *height,
            (Size::Wall, Profile::Path { width, .. }) => *width,
            (Size::Wall, _) => *wall,
            (Size::Width, Profile::Rect { w, .. }) => *w,
            (Size::Depth, Profile::Rect { h, .. }) => *h,
            (Size::Depth, Profile::Ellipse { ry, .. }) => ry * 2.0,
            (_, Profile::Ellipse { rx, .. }) => rx * 2.0,
            _ => 0.0,
        },
    }
}

/// Give a size a number that the pointer no longer changes.
pub fn fix(app: &mut App, size: Size, value: f64) {
    app.typing.fixed[size as usize] = Some(value);
    hold(app);
}

/// Put the typed sizes into what is being drawn.
pub fn hold(app: &mut App) {
    let typing = &app.typing;
    match &mut app.draft {
        Draft::None => {}
        Draft::Footprint { start, cur } => {
            let mut d = *cur - *start;
            if let Some(w) = typing.fixed(Size::Width) {
                d.x = w.copysign(d.x);
            }
            if let Some(h) = typing.fixed(Size::Depth) {
                d.y = h.copysign(d.y);
            }
            if let Some(across) = typing.fixed(Size::Diameter) {
                d = d.normalize_or(DVec3::X) * across / 2.0;
            }
            *cur = *start + d;
        }
        Draft::Points { pts, cur } => {
            if let Some(last) = pts.last() {
                *cur = typing.held(last.place(), *cur, 0.0);
            }
        }
        Draft::Pull { profile, origin, height, wall, height_locked, kind, .. } => {
            // The corner the base was drawn from stays where it is.
            for (axis, size) in [(0, Size::Width), (1, Size::Depth)] {
                let Some(n) = typing.fixed(size) else { continue };
                match (&mut *profile, axis) {
                    (Profile::Rect { w, .. }, 0) => *w = n,
                    (Profile::Rect { h, .. }, _) => *h = n,
                    (Profile::Ellipse { rx, .. }, 0) => *rx = n / 2.0,
                    (Profile::Ellipse { ry, .. }, _) => *ry = n / 2.0,
                    _ => continue,
                }
                origin[axis] = typing.start[axis] + typing.way[axis] * n / 2.0;
            }
            if let (Some(n), Profile::Ellipse { rx, ry }) = (typing.fixed(Size::Diameter), &mut *profile) {
                (*rx, *ry) = (n / 2.0, n / 2.0);
                if *kind == Tool::Sphere {
                    *height = n;
                }
            }
            if let Some(n) = typing.fixed(Size::Height) {
                *height = n;
                *height_locked = true;
            }
            if let Some(n) = typing.fixed(Size::Wall) {
                match profile {
                    Profile::Path { width, .. } => *width = n.max(0.4),
                    _ => *wall = n,
                }
            }
        }
    }
}

/// Light a size for typing, as Tab does.
pub fn light(app: &mut App, size: Size) {
    app.typing.lit = Some(size);
    app.typing.text.clear();
}

/// Let the pointer set this size again.
fn release(app: &mut App, size: Size) {
    app.typing.fixed[size as usize] = None;
    if let (Size::Height, Draft::Pull { height_locked, .. }) = (size, &mut app.draft) {
        *height_locked = false;
    }
}

/// Whether something else has the keyboard now.
pub fn busy(app: &App, ctx: &egui::Context) -> bool {
    ctx.egui_wants_keyboard_input() || app.command.open || app.command.form.is_some() || app.confirm_discard.is_some() || app.pie.is_some() || app.flyout.is_some() || app.settings_form.open || app.library.open
}

/// Take what belongs to the shape being drawn out of the events of this
/// frame, before Tab moves the focus and digits turn the view.
pub fn keys(app: &mut App, events: &mut Vec<Event>) {
    if app.draft == Draft::None {
        app.typing = Typing::default();
        return;
    }
    let starts = |t: &str| t.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '.' | ',' | '(' | '-' | '−'));
    let types = !app.typing.text.is_empty() || events.iter().any(|e| matches!(e, Event::Text(t) if starts(t)));
    let mut left = Vec::with_capacity(events.len());
    for event in events.drain(..) {
        // A key may have finished the shape; the rest is not for it.
        let Some(size) = lit(app) else {
            left.push(event);
            continue;
        };
        match &event {
            Event::Text(t) if types && (!app.typing.text.is_empty() || starts(t)) => {
                app.typing.text.extend(t.chars().filter(|c| !c.is_control()).take(40));
                typed(app, size);
            }
            Event::Paste(t) if size.read(t).is_some() => {
                app.typing.text = t.trim().to_owned();
                typed(app, size);
            }
            Event::Key { key, pressed: true, modifiers, .. } if !modifiers.command && !modifiers.ctrl && !modifiers.alt => match key {
                Key::Tab => next(app, size, modifiers.shift),
                Key::Enter => enter(app, size),
                Key::Escape if app.typing.text.is_empty() => app.draft = Draft::None,
                Key::Escape => {
                    app.typing.text.clear();
                    release(app, size);
                }
                Key::Backspace if !app.typing.text.is_empty() => {
                    app.typing.text.pop();
                    typed(app, size);
                }
                Key::Backspace if app.typing.fixed(size).is_some() => release(app, size),
                Key::Backspace => {
                    if let Draft::Points { pts, .. } = &mut app.draft {
                        pts.pop();
                    }
                }
                _ if types => {}
                _ => left.push(event),
            },
            _ => left.push(event),
        }
    }
    *events = left;
}

/// The text has changed: the shape follows as soon as it makes sense.
fn typed(app: &mut App, size: Size) {
    app.typing.lit = Some(size);
    app.typing.refused = false;
    if app.typing.text.is_empty() {
        release(app, size);
    } else if let Some(n) = size.read(&app.typing.text) {
        fix(app, size, n);
    }
}

/// Whether what stands in the lit size can be used. Says so if not.
fn accept(app: &mut App, size: Size) -> bool {
    app.typing.refused = !app.typing.text.is_empty() && size.read(&app.typing.text).is_none();
    if !app.typing.refused {
        app.typing.text.clear();
    }
    !app.typing.refused
}

fn next(app: &mut App, size: Size, back: bool) {
    if !accept(app, size) {
        return;
    }
    let all = sizes(app);
    let at = all.iter().position(|s| *s == size).unwrap_or(0);
    app.typing.lit = Some(all[(at + if back { all.len() - 1 } else { 1 }) % all.len()]);
}

/// One step on: from the base to the height, from there to the finished
/// part, or to the next corner of an outline.
fn enter(app: &mut App, size: Size) {
    if !accept(app, size) {
        return;
    }
    let (index, at) = app.typing.at.unwrap_or((app.active_view, app.view_rects[app.active_view].center()));
    let (cam, rect) = (app.views[index], app.view_rects[index]);
    let set = app.typing.fixed(Size::Length).is_some() || app.typing.fixed(Size::Angle).is_some();
    match &mut app.draft {
        Draft::Pull { .. } => app.commit_draft(),
        Draft::Footprint { .. } => crate::viewport::finish_footprint(app, at, &cam, rect),
        Draft::Points { pts, cur } if set => {
            if pts.last().is_none_or(|l| (l.place() - *cur).length() > 1e-6) {
                pts.push(Knot::corner(*cur));
            }
            app.typing.next_corner();
        }
        Draft::Points { .. } => crate::pen::finish(app, at, &cam, rect, false),
        Draft::None => {}
    }
}

/// The sizes at the pointer.
pub fn card(app: &App, painter: &egui::Painter, rect: Rect, index: usize) {
    let (Some((view, at)), Some(lit)) = (app.typing.at, lit(app)) else { return };
    if view != index {
        return;
    }
    let skin = &app.skin;
    let all = sizes(app);
    let (words, digits, small) = (skin.font(12.0), skin.digits(), skin.font(10.0));
    let text = |t: String, font: &egui::FontId, color| painter.layout_no_wrap(t, font.clone(), color);
    let names: Vec<_> = all.iter().map(|s| text(tr(name(app, *s)), &words, if *s == lit { skin.text } else { skin.muted })).collect();
    let numbers: Vec<_> = all
        .iter()
        .map(|s| {
            if *s == lit && !app.typing.text.is_empty() {
                return text(format!("{}|", app.typing.text), &digits, if app.typing.refused { skin.danger } else { skin.text });
            }
            let n = format!("{:.2}", value(app, *s));
            text(crate::measure!("{}{}", n.trim_end_matches('0').trim_end_matches('.'), s.unit()), &digits, skin.text)
        })
        .collect();
    let foot = if app.typing.refused { text(tr("typing-refused"), &small, skin.danger) } else { text(tr("typing-keys"), &small, skin.muted) };
    let widest = |list: &[std::sync::Arc<egui::Galley>]| list.iter().map(|g| g.size().x).fold(0.0, f32::max);
    let (pad, gap) = (8.0, 10.0);
    let line = digits.size + 10.0;
    let left = widest(&names);
    let field = widest(&numbers).max(line * 3.0) + 12.0;
    let lock = line;
    let size = Vec2::new((left + gap + field + lock).max(foot.size().x) + pad * 2.0, line * all.len() as f32 + foot.size().y + pad * 2.0 + 4.0);
    // Below the pointer, or above it where there is no room.
    let mut min = at + Vec2::new(22.0, 20.0);
    if min.x + size.x > rect.right() - 4.0 {
        min.x = at.x - 22.0 - size.x;
    }
    if min.y + size.y > rect.bottom() - 4.0 {
        min.y = at.y - 20.0 - size.y;
    }
    let min = min.max(rect.min + Vec2::splat(4.0));
    let card = Rect::from_min_size(min, size);
    crate::start::note(painter.ctx(), "size-card", card);
    painter.add(skin.cast(crate::skin::Depth::Float).as_shape(card, skin.radius));
    painter.rect(card, skin.radius, skin.elevated, skin.outline(), egui::StrokeKind::Inside);
    for (i, ((name, number), s)) in names.into_iter().zip(numbers).zip(all).enumerate() {
        let top = card.top() + pad + line * i as f32;
        let middle = top + line / 2.0;
        let place = |x: f32, g: &egui::Galley| Pos2::new(x, middle - g.size().y / 2.0);
        painter.galley(place(card.left() + pad, &name), name.clone(), skin.muted);
        let field = Rect::from_min_size(Pos2::new(card.left() + pad + left + gap, top + 1.0), Vec2::new(field, line - 2.0));
        if *s == lit {
            let edge = if app.typing.refused { skin.danger } else { skin.accent };
            painter.rect(field, skin.small_radius(), skin.input, Stroke::new(1.5, edge), egui::StrokeKind::Inside);
        }
        painter.galley(place(field.left() + 6.0, &number), number.clone(), skin.text);
        // Typed: the pointer leaves it alone.
        if app.typing.fixed(*s).is_some() {
            painter.text(Pos2::new(field.right() + lock / 2.0, middle), egui::Align2::CENTER_CENTER, icon::LOCK_SIMPLE, words.clone(), skin.accent_2);
        }
    }
    painter.galley(Pos2::new(card.left() + pad, card.bottom() - pad - foot.size().y), foot, skin.muted);
}

#[cfg(test)]
mod tests {
    use super::*;
    use gp_kernel::shape::{Fill, Shape};

    fn key(key: Key) -> Event {
        Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }
    }

    /// Type like a hand: letters and digits, `>` for Tab, `!` for Enter.
    fn write(app: &mut App, text: &str) {
        for c in text.chars() {
            let mut events = match c {
                '>' => vec![key(Key::Tab)],
                '!' => vec![key(Key::Enter)],
                '<' => vec![key(Key::Backspace)],
                c => vec![Key::from_name(&c.to_string()).map_or_else(|| key(Key::Space), key), Event::Text(c.to_string())],
            };
            keys(app, &mut events);
            assert!(events.is_empty(), "{c} went past the shape: {events:?}");
        }
    }

    fn app(tool: Tool, draft: Draft) -> App {
        let (mut app, _) = crate::command::tests::app("typing");
        app.view_rects = [Rect::from_min_size(Pos2::ZERO, Vec2::splat(600.0)); 4];
        app.set_tool(tool);
        app.draft = draft;
        app
    }

    fn base() -> Draft {
        Draft::Footprint { start: DVec3::new(10.0, 10.0, 0.0), cur: DVec3::new(3.0, 22.0, 0.0) }
    }

    #[test]
    fn a_box_is_drawn_by_numbers_alone() {
        let mut app = app(Tool::Box, base());
        write(&mut app, "40>30!20!");
        assert_eq!(app.draft, Draft::None);
        let part = app.doc.parts.last().unwrap();
        assert_eq!(part.shape, Shape::Box { size: [40.0, 30.0, 20.0] });
        assert_eq!(part.fill, Fill::Solid);
        // From the corner it was begun at, the way the pointer went.
        assert_eq!(part.transform.pos, [-10.0, 25.0, 0.0]);
    }

    #[test]
    fn sizes_can_be_typed_after_the_base_too_and_the_corner_stays() {
        let mut app = app(Tool::Box, base());
        write(&mut app, "!");
        assert_eq!(lit(&app), Some(Size::Height));
        write(&mut app, "20>1.2>1in>40/2!");
        let part = app.doc.parts.last().unwrap();
        assert_eq!(part.shape, Shape::Box { size: [25.4, 20.0, 20.0] });
        assert!(matches!(part.fill, Fill::Shell { wall, .. } if wall == 1.2));
        assert_eq!(part.transform.pos, [-2.7, 20.0, 0.0]);
    }

    #[test]
    fn nonsense_stops_at_its_size_and_backspace_gives_it_back() {
        let mut app = app(Tool::Cylinder, base());
        write(&mut app, "12/!");
        assert!(app.typing.refused && matches!(app.draft, Draft::Footprint { .. }));
        // What made sense last still stands.
        assert_eq!(value(&app, Size::Diameter), 12.0);
        write(&mut app, "<<<");
        assert_eq!(app.typing.fixed(Size::Diameter), None);
        write(&mut app, "0!");
        assert!(app.typing.refused);
        write(&mut app, "<8!5!");
        assert!(matches!(app.doc.parts.last().unwrap().shape, Shape::Cylinder { radius, height, .. } if radius == 4.0 && height == 5.0));
    }

    #[test]
    fn corners_go_by_length_and_angle() {
        let zero = Draft::Points { pts: vec![Knot::corner(DVec3::ZERO)], cur: DVec3::new(9.0, 1.0, 0.0) };
        let mut app = app(Tool::Polygon, zero);
        write(&mut app, "30>0!");
        write(&mut app, "20>90!");
        let Draft::Points { pts, .. } = &app.draft else { panic!() };
        assert!(pts.len() == 3 && (pts[2].place() - DVec3::new(30.0, 20.0, 0.0)).length() < 1e-9, "{pts:?}");
        // Nothing typed: Enter closes it, and the height comes next.
        write(&mut app, "!7!");
        assert!(matches!(app.doc.parts.last().unwrap().shape, Shape::Extrude { height, .. } if height == 7.0));
    }

    #[test]
    fn a_box_drawn_from_the_front_or_side_stands_upright() {
        // X and Y of the drawing, and the way to the eye.
        let views = [
            ([DVec3::X, DVec3::Z, -DVec3::Y], [40.0, 20.0, 30.0], [30.0, -10.0, 10.0], ["label-width", "label-height", "label-depth"]),
            ([DVec3::Y, DVec3::Z, DVec3::X], [20.0, 40.0, 30.0], [10.0, 30.0, 10.0], ["label-depth", "label-height", "label-width"]),
        ];
        for ([x, y, z], size, pos, names) in views {
            let mut app = app(Tool::Box, Draft::Footprint { start: DVec3::new(10.0, 10.0, 0.0), cur: DVec3::new(12.0, 12.0, 0.0) });
            app.draft_turn = gp_kernel::glam::DQuat::from_mat3(&gp_kernel::glam::DMat3::from_cols(x, y, z));
            assert_eq!([Size::Width, Size::Depth, Size::Height].map(|s| name(&app, s)), names);
            write(&mut app, "40>30!20!");
            let part = app.doc.parts.last().unwrap();
            assert_eq!((&part.shape, part.transform.pos, part.transform.rot_deg), (&Shape::Box { size }, pos, [0.0; 3]));
        }
    }

    #[test]
    fn a_cylinder_drawn_from_the_front_lies_that_way() {
        let mut app = app(Tool::Cylinder, Draft::Footprint { start: DVec3::new(10.0, 10.0, 0.0), cur: DVec3::new(12.0, 12.0, 0.0) });
        app.draft_turn = gp_kernel::glam::DQuat::from_mat3(&gp_kernel::glam::DMat3::from_cols(DVec3::X, DVec3::Z, -DVec3::Y));
        write(&mut app, "8!20!");
        app.build_parts();
        let (lo, hi) = app.scene.bounds(&app.doc, None).unwrap();
        assert!((lo - DVec3::new(6.0, -20.0, 6.0)).length() < 0.1 && (hi - DVec3::new(14.0, 0.0, 14.0)).length() < 0.1, "{lo} {hi}");
    }

    #[test]
    fn with_nothing_drawn_the_keys_are_left_alone() {
        let mut app = app(Tool::Box, Draft::None);
        let mut events = vec![key(Key::Num4), Event::Text("4".into()), key(Key::Tab)];
        keys(&mut app, &mut events);
        assert_eq!(events.len(), 3);
        // While drawing, a letter that types nothing is still a shortcut.
        app.draft = base();
        let mut events = vec![key(Key::F), Event::Text("f".into())];
        keys(&mut app, &mut events);
        assert_eq!(events.len(), 2);
    }

    #[test]
    fn the_pointer_keeps_what_is_not_typed() {
        let typing = |length, angle| {
            let mut t = Typing::default();
            t.fixed[Size::Length as usize] = length;
            t.fixed[Size::Angle as usize] = angle;
            t.held(DVec3::ZERO, DVec3::new(30.4, 40.0, 0.0), 1.0)
        };
        assert_eq!(typing(None, None), DVec3::new(30.4, 40.0, 0.0));
        assert!((typing(Some(10.0), None).length() - 10.0).abs() < 1e-9);
        assert_eq!(typing(None, Some(0.0)), DVec3::new(30.0, 0.0, 0.0));
        assert_eq!(typing(None, Some(180.0)).length(), 0.0);
    }
}
