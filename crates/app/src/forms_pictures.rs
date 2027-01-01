//! Small drawings with the names of the sizes on them, for forms where the
//! words alone are not enough. The size being changed is lit.

use std::f32::consts::{PI, TAU};

use eframe::egui::{self, Align2, Color32, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2};
use gp_kernel::linkage;
use gp_kernel::glam::DVec2;
use serde_json::Value;

use crate::forms_table::Values;
use crate::i18n::tr;
use crate::skin::Skin;

/// Drawn on a sheet 200 wide and 100 high, whatever its size on the screen.
struct Sheet<'a> {
    painter: egui::Painter,
    rect: Rect,
    skin: &'a Skin,
    hot: &'a str,
}

const DOWN: Vec2 = Vec2::new(0.0, 9.0);
const UP: Vec2 = Vec2::new(0.0, -9.0);
const RIGHT: Vec2 = Vec2::new(5.0, 0.0);
const LEFT: Vec2 = Vec2::new(-5.0, 0.0);

impl Sheet<'_> {
    fn at(&self, x: f32, y: f32) -> Pos2 {
        self.rect.min + Vec2::new(x, y) * self.scale()
    }
    fn scale(&self) -> f32 {
        self.rect.width() / 200.0
    }
    fn pen(&self) -> Stroke {
        Stroke::new(1.4, self.skin.text)
    }
    fn fill(&self) -> Color32 {
        crate::skin::mix(self.skin.background, self.skin.muted, 0.28)
    }
    fn shape(&self, points: &[(f32, f32)]) {
        let points: Vec<Pos2> = points.iter().map(|p| self.at(p.0, p.1)).collect();
        self.painter.add(Shape::convex_polygon(points, self.fill(), self.pen()));
    }
    /// An outline that need not be convex, without a fill.
    fn outline(&self, points: impl Iterator<Item = (f32, f32)>) {
        self.painter.add(Shape::closed_line(points.map(|p| self.at(p.0, p.1)).collect(), self.pen()));
    }
    fn block(&self, x: f32, y: f32, w: f32, h: f32) {
        self.shape(&[(x, y), (x + w, y), (x + w, y + h), (x, y + h)]);
    }
    fn disc(&self, x: f32, y: f32, r: f32) {
        self.painter.circle(self.at(x, y), r * self.scale(), self.fill(), self.pen());
    }
    fn hole(&self, x: f32, y: f32, r: f32) {
        self.painter.circle(self.at(x, y), r * self.scale(), self.skin.background, self.pen());
    }
    fn bar(&self, a: (f32, f32), b: (f32, f32)) {
        let k = self.scale();
        self.painter.line_segment([self.at(a.0, a.1), self.at(b.0, b.1)], Stroke::new(9.0 * k, self.skin.text));
        self.painter.line_segment([self.at(a.0, a.1), self.at(b.0, b.1)], Stroke::new(9.0 * k - 2.6, self.fill()));
        for p in [a, b] {
            self.hole(p.0, p.1, 2.6);
        }
    }
    /// A size: a line with ends from `a` to `b`, and its name beside it.
    fn size(&self, field: &str, label: &str, a: (f32, f32), b: (f32, f32), beside: Vec2) {
        let color = if self.hot == field { self.skin.accent_2 } else { self.skin.accent };
        let width = if self.hot == field { 2.4 } else { 1.2 };
        let (a, b) = (self.at(a.0, a.1), self.at(b.0, b.1));
        self.painter.line_segment([a, b], Stroke::new(width, color));
        let end = (b - a).normalized().rot90() * 3.5;
        for p in [a, b] {
            self.painter.line_segment([p - end, p + end], Stroke::new(width, color));
        }
        self.name(a + (b - a) / 2.0 + beside * self.scale().max(1.0), field, label, beside);
    }
    fn name(&self, at: Pos2, field: &str, label: &str, beside: Vec2) {
        // No words, no ground behind them: it would cut the measured line.
        if label.is_empty() {
            return;
        }
        let color = if self.hot == field { self.skin.accent_2 } else { self.skin.text };
        let align = if beside.x > 0.0 { Align2::LEFT_CENTER } else if beside.x < 0.0 { Align2::RIGHT_CENTER } else { Align2::CENTER_CENTER };
        let galley = self.painter.layout_no_wrap(tr(label), self.skin.font(11.0), color);
        // A long word in another language stays on the sheet.
        let area = align.anchor_size(at, galley.size());
        let inside = self.rect.shrink(2.0);
        let shift = Vec2::new((inside.left() - area.left()).max(0.0) + (inside.right() - area.right()).min(0.0), (inside.top() - area.top()).max(0.0) + (inside.bottom() - area.bottom()).min(0.0));
        let area = area.translate(shift);
        self.painter.rect_filled(area.expand(1.0), 2.0, crate::skin::faded(self.skin.background, 0.8));
        self.painter.galley(area.min, galley, color);
    }
    /// A bar `w` thick with square ends.
    fn bar_of(&self, a: (f32, f32), b: (f32, f32), w: f32) {
        let (a, b) = (self.at(a.0, a.1), self.at(b.0, b.1));
        let side = (b - a).normalized().rot90() * (w / 2.0 * self.scale());
        self.painter.add(Shape::convex_polygon(vec![a + side, b + side, b - side, a - side], self.fill(), self.pen()));
    }
    fn ink(&self, field: &str) -> Stroke {
        if self.hot == field { Stroke::new(2.4, self.skin.accent_2) } else { Stroke::new(1.2, self.skin.accent) }
    }
    /// A name with a line from it to what it means.
    fn points_to(&self, field: &str, label: &str, from: (f32, f32), to: (f32, f32)) {
        self.painter.line_segment([self.at(from.0, from.1), self.at(to.0, to.1)], self.ink(field));
        self.painter.circle_filled(self.at(to.0, to.1), 2.4, self.ink(field).color);
        self.name(self.at(from.0, from.1), field, label, Vec2::ZERO);
    }
    /// An arrow for what pushes or pulls: at the left end, or from above.
    fn push(&self, field: &str, label: &str, at: (f32, f32), pull: bool) {
        let down = at.0 > 60.0;
        let (from, way) = if down { ((at.0, at.1 + 8.0), Vec2::new(0.0, 20.0)) } else if pull { ((24.0, 46.0), Vec2::new(-20.0, 0.0)) } else { ((6.0, 46.0), Vec2::new(20.0, 0.0)) };
        self.painter.arrow(self.at(from.0, from.1), way * self.scale(), self.ink(field));
        self.name(self.at(at.0, at.1), field, label, Vec2::ZERO);
    }
    /// A turn between two angles, in radians, clockwise from the right.
    fn arc(&self, field: &str, label: &str, at: (f32, f32), r: f32, from_to: (f32, f32), name: (f32, f32)) {
        let points = (0..=20).map(|i| {
            let a = from_to.0 + (from_to.1 - from_to.0) * i as f32 / 20.0;
            self.at(at.0 + r * a.cos(), at.1 + r * a.sin())
        });
        self.painter.add(Shape::line(points.collect(), self.ink(field)));
        self.name(self.at(name.0, name.1), field, label, LEFT);
    }
    fn wheel(&self, x: f32, y: f32, root: f32, tip: f32, teeth: usize) {
        self.disc(x, y, root);
        self.outline((0..teeth * 4).map(|i| {
            let a = TAU * (i as f32 + 0.5) / (teeth * 4) as f32;
            let r = if i % 4 < 2 { tip } else { root };
            (x + r * a.cos(), y + r * a.sin())
        }));
    }
}

/// The picture of a form, when it has one.
pub fn show(ui: &mut Ui, skin: &Skin, key: &str, v: &Values, hot: &str) {
    if !has(key) {
        return;
    }
    let wide = ui.available_width().min(320.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(wide, wide / 2.0), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, tr("form-picture")));
    let s = Sheet { painter: ui.painter_at(rect), rect, skin, hot };
    s.painter.rect(rect, skin.small_radius(), skin.background, Stroke::new(1.0, skin.border), egui::StrokeKind::Inside);
    let said = |name: &str| v.get(name).and_then(Value::as_str).unwrap_or("");
    // What a cam moves is its kind, under another name.
    if key != "add-four-bar" || !four_bar(&s, v) {
        draw(&s, key, said(if matches!(key, "add-curve-cam" | "add-cam-follower") { "follower" } else { "kind" }));
    }
    components(&s, key, &said);
    ui.add_space(4.0);
}

pub fn has(key: &str) -> bool {
    matches!(key, "add-planetary" | "add-boss" | "add-insert" | "add-pin-hinge" | "add-dovetail" | "add-cam" | "add-curve-cam" | "add-cam-follower" | "add-ratchet" | "add-geneva" | "add-escapement" | "add-four-bar" | "add-crank-slider" | "add-spring" | "add-coil-spring" | "add-pull-spring" | "add-torsion-spring" | "add-clock-spring" | "add-leaf-spring" | "add-disc-spring" | "add-wave-spring" | "add-zigzag-spring" | "add-snap-hook" | "add-snap-clip" | "add-living-hinge" | "joint-ball" | "add-belt-drive" | "add-chain-drive" | "add-cycloidal" | "add-strain-wave" | "add-gearbox" | "add-compound-gear" | "add-planetary-gearbox" | "add-crank") || WITH_COMPONENTS.contains(&key)
}

/// The forms drawn in `components`.
const WITH_COMPONENTS: [&str; 17] = [
    "add-bearing", "add-linear-bearing", "add-magnet", "add-pulley", "add-belt", "add-knob", "add-collar", "add-coupler", "add-hub", "add-foot", "add-handle", "add-cable-clip", "add-beam", "add-corner-bracket", "add-gusset", "add-truss", "add-pattern",
];

/// The bars as long as they are to be, and the line the pen draws. False when
/// they cannot go round: then there is nothing true to show.
fn four_bar(s: &Sheet, v: &Values) -> bool {
    let num = |name: &str| crate::forms_table::num(v, name);
    let pen = v.get("pen") == Some(&Value::Bool(true));
    let bars = linkage::Bars { crank: num("crank"), coupler: num("coupler"), rocker: num("rocker"), ground: num("ground"), width: 0.0, thickness: 0.0, pin: 0.0, pen: pen.then(|| [num("point_along"), num("point_out")]) };
    let Some(turn) = (0..120).map(|i| linkage::four_bar_at(&bars, 3.0 * f64::from(i))).collect::<Option<Vec<_>>>() else { return false };
    let [b, c, p] = turn[20];
    let (a, d) = (DVec2::ZERO, DVec2::new(bars.ground, 0.0));
    let mut all = vec![a, b, c, d];
    if pen {
        all.extend(turn.iter().map(|t| t[2]));
    }
    let (low, high) = all.iter().fold((a, a), |(low, high), p| (low.min(*p), high.max(*p)));
    let k = (150.0 / (high.x - low.x).max(1e-6)).min(68.0 / (high.y - low.y).max(1e-6));
    let middle = (low + high) / 2.0;
    let on = |p: DVec2| ((100.0 + (p.x - middle.x) * k) as f32, (50.0 - (p.y - middle.y) * k) as f32);
    s.bar(on(a), on(d));
    s.bar(on(a), on(b));
    s.bar(on(c), on(d));
    if pen {
        s.bar(on(b), on(p));
        s.bar(on(c), on(p));
    }
    s.bar(on(b), on(c));
    if pen {
        let line = turn.iter().map(|t| on(t[2])).map(|p| s.at(p.0, p.1)).collect();
        s.painter.add(Shape::closed_line(line, s.ink(if s.hot == "point_out" { "point_out" } else { "point_along" })));
    }
    // Each name on the side of its bar that looks away from the others.
    let heart = (a + b + c + d) / 4.0;
    for (field, label, from, to) in [("crank", "form-crank", a, b), ("coupler", "form-coupler", b, c), ("rocker", "form-rocker", c, d), ("ground", "form-ground", a, d)] {
        let half = (from + to) / 2.0;
        let side = (to - from).perp().normalize_or_zero();
        let side = if side.dot(half - heart) < 0.0 { -side } else { side };
        let (x, y) = on(half);
        let (away, beside) = if side.x.abs() > 0.6 { (6.0, if side.x > 0.0 { RIGHT } else { LEFT }) } else { (11.0, Vec2::ZERO) };
        s.name(s.at(x + side.x as f32 * away, y - side.y as f32 * away), field, label, beside);
    }
    true
}

fn draw(s: &Sheet, key: &str, kind: &str) {
    match key {
        "add-planetary" => {
            s.disc(70.0, 50.0, 46.0);
            s.hole(70.0, 50.0, 38.0);
            s.wheel(70.0, 50.0, 11.0, 14.0, 10);
            for i in 0..3 {
                let a = TAU * i as f32 / 3.0 - PI / 2.0;
                s.wheel(70.0 + 25.0 * a.cos(), 50.0 + 25.0 * a.sin(), 9.0, 12.0, 9);
            }
            s.hole(70.0, 50.0, 3.5);
            s.size("rim", "form-rim", (108.0, 50.0), (116.0, 50.0), RIGHT * 1.8);
            s.name(s.at(126.0, 20.0), "planet_teeth", "form-planet-teeth", RIGHT);
            s.name(s.at(126.0, 80.0), "sun_teeth", "form-sun-teeth", RIGHT);
            let line = |field: &str, a: (f32, f32), b: (f32, f32)| s.painter.line_segment([s.at(a.0, a.1), s.at(b.0, b.1)], Stroke::new(1.0, if s.hot == field { s.skin.accent_2 } else { s.skin.accent }));
            line("planet_teeth", (80.0, 23.0), (125.0, 20.0));
            line("sun_teeth", (79.0, 56.0), (125.0, 80.0));
        }
        "add-boss" | "add-insert" => {
            s.block(20.0, 84.0, 160.0, 8.0);
            s.block(72.0, 20.0, 56.0, 64.0);
            s.painter.rect_filled(Rect::from_two_pos(s.at(86.0, 19.0), s.at(114.0, 66.0)), 0.0, s.skin.background);
            s.painter.add(Shape::line(vec![s.at(86.0, 20.0), s.at(86.0, 66.0), s.at(114.0, 66.0), s.at(114.0, 20.0)], s.pen()));
            s.size("height", "label-height", (56.0, 20.0), (56.0, 84.0), LEFT);
            s.size("wall", "form-wall-around", (114.0, 34.0), (128.0, 34.0), RIGHT * 3.0);
            s.size("size", "form-screw", (86.0, 12.0), (114.0, 12.0), RIGHT * 5.0);
        }
        "add-pin-hinge" => {
            for i in 0..5 {
                let x = 40.0 + 24.0 * i as f32;
                s.block(x, 42.0, 23.0, 14.0);
            }
            s.block(40.0, 56.0, 119.0, 26.0);
            s.block(40.0, 16.0, 119.0, 26.0);
            s.painter.line_segment([s.at(36.0, 49.0), s.at(163.0, 49.0)], Stroke::new(1.0, s.skin.muted));
            s.size("length", "label-length", (40.0, 90.0), (159.0, 90.0), Vec2::new(0.0, 0.01));
            s.size("leaf_width", "form-leaf", (32.0, 56.0), (32.0, 82.0), LEFT);
            s.name(s.at(166.0, 49.0), "pin_diameter", "form-pin", RIGHT * 0.2);
            s.name(s.at(99.0, 49.0), "knuckles", "form-knuckles", Vec2::ZERO);
        }
        "add-dovetail" => {
            s.block(30.0, 74.0, 120.0, 14.0);
            s.shape(&[(76.0, 74.0), (104.0, 74.0), (120.0, 40.0), (60.0, 40.0)]);
            s.outline([(30.0, 70.0), (74.0, 70.0), (56.0, 36.0), (124.0, 36.0), (106.0, 70.0), (150.0, 70.0), (150.0, 20.0), (30.0, 20.0)].into_iter());
            s.size("width", "form-tail-width", (60.0, 30.0), (120.0, 30.0), UP * 0.0);
            s.size("depth", "form-tail-depth", (134.0, 40.0), (134.0, 74.0), RIGHT);
            s.name(s.at(70.0, 62.0), "angle", "form-angle", LEFT);
        }
        "add-cam" | "add-cam-follower" => {
            let at = (74.0, 52.0);
            let (base, lift) = (20.0, 20.0);
            let snail = kind == "snail";
            s.outline((0..90).map(|i| {
                let a = TAU * i as f32 / 90.0;
                let r = if snail { base + lift * (1.0 - a / TAU) } else { base + lift * (1.0 + a.cos()) / 2.0 };
                (at.0 + r * a.cos(), at.1 - r * a.sin())
            }));
            if key == "add-cam" {
                s.painter.circle_stroke(s.at(at.0, at.1), base * s.scale(), Stroke::new(1.0, s.skin.muted));
                s.size("base_radius", "form-base-radius", at, (at.0 - base, at.1), UP);
                s.size("lift", "form-lift", (at.0 + base, at.1), (at.0 + base + lift, at.1), DOWN);
            } else if kind == "roller" {
                s.block(122.0, 46.0, 49.0, 12.0);
                s.disc(124.0, 52.0, 9.0);
                s.hole(124.0, 52.0, 3.4);
                s.size("length", "label-length", (124.0, 72.0), (171.0, 72.0), DOWN);
                s.size("roller", "form-roller", (115.0, 34.0), (133.0, 34.0), UP);
            } else {
                s.block(115.0, 45.0, 56.0, 14.0);
                s.size("length", "label-length", (115.0, 72.0), (171.0, 72.0), DOWN);
                s.size("width", "label-width", (179.0, 45.0), (179.0, 59.0), UP * 2.0);
            }
            s.hole(at.0, at.1, 4.0);
        }
        "add-curve-cam" => {
            // Turned so that the follower stands on the top.
            let (at, base, lift, wheel) = ((60.0, 50.0), 20.0, 16.0, 9.0);
            let high = |a: f32| {
                let t = a.rem_euclid(TAU) / TAU * 4.0;
                let eased = |t: f32| (1.0 - (t * PI).cos()) / 2.0;
                match t as u32 { 0 => eased(t), 1 => 1.0, 2 => 1.0 - eased(t - 2.0), _ => 0.0 }
            };
            s.outline((0..120).map(|i| {
                let a = TAU * i as f32 / 120.0;
                let r = base + lift * high(a + TAU / 4.0);
                (at.0 + r * a.cos(), at.1 - r * a.sin())
            }));
            s.hole(at.0, at.1, 4.0);
            s.size("base_radius", "form-base-radius", at, (at.0 - base, at.1), DOWN);
            let x = at.0 + base + lift + 1.0;
            if kind == "flat" {
                s.block(x, 30.0, 5.0, 40.0);
                s.block(x + 5.0, 43.0, 60.0, 14.0);
            } else {
                s.block(x + wheel, 43.0, 56.0, 14.0);
                s.disc(x + wheel, 50.0, wheel);
                s.hole(x + wheel, 50.0, 3.5);
                s.size("roller", "form-roller", (x, 66.0), (x + 2.0 * wheel, 66.0), DOWN);
            }
            s.size("length", "form-follower-length", (x + wheel, 34.0), (x + wheel + 56.0, 34.0), UP);
        }
        "add-ratchet" => {
            let n = 14;
            s.outline((0..n).flat_map(|i| {
                let (a, b) = (TAU * i as f32 / n as f32, TAU * (i + 1) as f32 / n as f32);
                [(80.0 + 42.0 * a.cos(), 50.0 - 42.0 * a.sin()), (80.0 + 34.0 * b.cos(), 50.0 - 34.0 * b.sin())]
            }));
            s.hole(80.0, 50.0, 7.0);
            s.shape(&[(116.0, 50.0), (122.0, 47.0), (152.0, 78.0), (146.0, 84.0)]);
            s.hole(148.0, 80.0, 3.0);
            s.size("diameter", "form-wheel", (38.0, 50.0), (72.0, 50.0), UP);
            s.name(s.at(80.0, 68.0), "bore", "gear-bore", Vec2::ZERO);
            s.name(s.at(128.0, 28.0), "tooth_depth", "form-tooth-depth", RIGHT);
            s.size("tooth_depth", "", (114.0, 34.0), (121.0, 31.0), Vec2::ZERO);
        }
        "add-geneva" => {
            let (cx, cy, r) = (128.0, 50.0, 40.0);
            s.disc(cx, cy, r);
            for i in 0..6 {
                let a = PI + PI / 6.0 + TAU * i as f32 / 6.0;
                let (d, side) = (Vec2::angled(a), Vec2::angled(a + PI / 2.0) * 2.6);
                let p = |k: f32, m: f32| (cx + d.x * k + side.x * m, cy + d.y * k + side.y * m);
                let quad: Vec<Pos2> = [p(17.0, 1.0), p(r + 1.0, 1.0), p(r + 1.0, -1.0), p(17.0, -1.0)].iter().map(|q| s.at(q.0, q.1)).collect();
                s.painter.add(Shape::convex_polygon(quad, s.skin.background, Stroke::new(1.0, s.skin.text)));
            }
            s.hole(cx, cy, 4.0);
            s.disc(60.0, 50.0, 28.0);
            s.hole(60.0, 50.0, 4.0);
            s.disc(38.0, 50.0, 3.4);
            s.size("crank_radius", "form-crank-radius", (38.0, 50.0), (60.0, 50.0), DOWN);
            s.name(s.at(150.0, 20.0), "slots", "form-slots", RIGHT);
        }
        "add-escapement" => {
            let n = 15;
            s.outline((0..n).flat_map(|i| {
                let (a, b) = (TAU * i as f32 / n as f32, TAU * (i as f32 + 0.75) / n as f32);
                [(80.0 + 36.0 * a.cos(), 60.0 + 36.0 * a.sin()), (80.0 + 27.0 * b.cos(), 60.0 + 27.0 * b.sin())]
            }));
            s.hole(80.0, 60.0, 5.0);
            s.painter.add(Shape::line([(52.0, 36.0), (56.0, 22.0), (80.0, 10.0), (104.0, 22.0), (108.0, 36.0)].map(|p| s.at(p.0, p.1)).to_vec(), Stroke::new(4.0, s.skin.text)));
            s.hole(80.0, 10.0, 3.4);
            s.size("diameter", "form-wheel", (130.0, 24.0), (130.0, 96.0), RIGHT);
            s.name(s.at(80.0, 76.0), "bore", "gear-bore", Vec2::ZERO);
        }
        "add-four-bar" => {
            let (a, b, c, d) = ((40.0, 78.0), (56.0, 50.0), (134.0, 24.0), (150.0, 78.0));
            s.bar(a, d);
            s.bar(a, b);
            s.bar(b, c);
            s.bar(c, d);
            s.name(s.at(41.0, 60.0), "crank", "form-crank", LEFT);
            s.name(s.at(90.0, 28.0), "coupler", "form-coupler", UP);
            s.name(s.at(150.0, 50.0), "rocker", "form-rocker", RIGHT);
            s.name(s.at(95.0, 91.0), "ground", "form-ground", DOWN);
        }
        "add-crank-slider" => {
            let (a, b, c) = ((36.0, 58.0), (52.0, 34.0), (138.0, 58.0));
            s.block(104.0, 48.0, 80.0, 4.0);
            s.block(104.0, 64.0, 80.0, 4.0);
            s.block(126.0, 52.0, 24.0, 12.0);
            s.bar(a, b);
            s.bar(b, c);
            s.name(s.at(36.0, 38.0), "crank", "form-crank", LEFT);
            s.name(s.at(98.0, 32.0), "rod", "form-rod", UP);
            s.name(s.at(144.0, 82.0), "", "form-slider-block", DOWN);
        }
        "add-spring" => {
            match kind {
                "zigzag" => zigzag(s),
                "leaf" => leaf(s),
                kind => coil(s, kind == "pull"),
            }
            s.size("across", "", (164.0, 22.0), (164.0, 70.0), Vec2::ZERO);
            s.name(s.at(164.0, 77.0), "across", "form-room-across", Vec2::ZERO);
            s.size("length", "form-room-along", (28.0, 91.0), (150.0, 91.0), Vec2::ZERO);
            s.push("force", "form-force", (26.0, 14.0), kind == "pull");
        }
        "add-coil-spring" | "add-pull-spring" => {
            let pull = key == "add-pull-spring";
            coil(s, pull);
            s.size("diameter", "", (160.0, 22.0), (160.0, 70.0), Vec2::ZERO);
            s.name(s.at(160.0, 77.0), "diameter", "form-outside", Vec2::ZERO);
            if !pull {
                s.size("length", "form-free-length", (40.0, 91.0), (140.0, 91.0), Vec2::ZERO);
            }
            s.name(s.at(102.0, 10.0), "turns", "form-turns", Vec2::ZERO);
            s.points_to("wire", "form-wire", (66.0, 10.0), (59.0, 28.0));
            s.push("travel", "form-movement", (26.0, 14.0), pull);
        }
        "add-torsion-spring" => {
            for r in [30.0, 23.0] {
                s.painter.circle_stroke(s.at(80.0, 46.0), r * s.scale(), s.pen());
            }
            s.bar_of((80.0, 72.5), (156.0, 72.5), 7.0);
            s.bar_of((53.5, 46.0), (53.5, 94.0), 7.0);
            s.size("leg", "form-leg", (80.0, 86.0), (156.0, 86.0), DOWN * 0.7);
            s.size("diameter", "", (50.0, 9.0), (110.0, 9.0), Vec2::ZERO);
            s.name(s.at(113.0, 9.0), "diameter", "form-outside", RIGHT);
            s.points_to("wire", "form-wire", (24.0, 24.0), (54.0, 40.0));
            s.arc("travel", "form-twist", (80.0, 46.0), 84.0, (0.02, 0.32), (178.0, 38.0));
        }
        "add-clock-spring" => {
            let at = (76.0, 50.0);
            let points = (0..=240).map(|i| {
                let t = i as f32 / 240.0;
                let (a, r) = (TAU * 4.0 * t, 11.0 + 31.0 * t);
                s.at(at.0 + r * a.cos(), at.1 + r * a.sin())
            });
            s.painter.add(Shape::line(points.collect(), Stroke::new(2.6, s.skin.text)));
            s.disc(at.0, at.1, 11.0);
            let hole = Rect::from_two_pos(s.at(at.0 - 4.5, at.1 - 4.5), s.at(at.0 + 4.5, at.1 + 4.5));
            s.painter.rect(hole, 0.0, s.skin.background, s.pen(), egui::StrokeKind::Middle);
            s.disc(at.0 + 46.0, at.1, 5.0);
            s.hole(at.0 + 46.0, at.1, 2.4);
            s.size("diameter", "form-outside", (34.0, 96.0), (118.0, 96.0), UP * 0.0);
            s.points_to("thickness", "form-strip", (136.0, 18.0), (103.0, 24.0));
            s.points_to("shaft", "form-shaft", (136.0, 74.0), (80.0, 53.0));
            s.name(s.at(20.0, 14.0), "turns", "form-turns", Vec2::ZERO);
        }
        "add-leaf-spring" => {
            if kind == "arch" {
                let bow = |t: f32, k: f32| (30.0 + 130.0 * t, 74.0 - (34.0 + k) * (PI * t).sin() - k * 0.4);
                s.painter.line_segment([s.at(20.0, 77.0), s.at(170.0, 77.0)], Stroke::new(1.0, s.skin.muted));
                s.outline((0..=30).map(|i| bow(i as f32 / 30.0, 6.0)).chain((0..=30).rev().map(|i| bow(i as f32 / 30.0, 0.0))));
                s.size("length", "form-strip-length", (30.0, 88.0), (160.0, 88.0), Vec2::ZERO);
                s.size("rise", "form-bow-height", (95.0, 41.0), (95.0, 76.0), RIGHT);
                s.points_to("thickness", "form-strip", (150.0, 30.0), (126.0, 48.0));
                s.push("travel", "form-movement", (95.0, 8.0), false);
            } else {
                leaf(s);
                s.size("length", "form-strip-length", (40.0, 24.0), (150.0, 24.0), UP * 0.8);
                s.size("travel", "form-movement", (158.0, 41.0), (158.0, 68.0), DOWN * 2.4);
                s.size("thickness", "form-strip", (70.0, 38.0), (70.0, 45.0), DOWN * 2.0);
            }
        }
        "add-belt-drive" | "add-chain-drive" => {
            let (a, b) = ((52.0, 50.0), (140.0, 50.0));
            let (r, big) = (17.0, 31.0);
            // Where the belt leaves the wheels.
            let lean = ((big - r) / (b.0 - a.0) as f32).asin();
            let (small, large) = (r + 4.0, big + 4.0);
            let mut way: Vec<Pos2> = Vec::new();
            let arc = |way: &mut Vec<Pos2>, c: (f32, f32), r: f32, from: f32, to: f32| way.extend((0..=30).map(|i| { let t = from + (to - from) * i as f32 / 30.0; s.at(c.0 + r * t.cos(), c.1 + r * t.sin()) }));
            arc(&mut way, a, small, PI / 2.0 + lean, 1.5 * PI - lean);
            arc(&mut way, b, large, -PI / 2.0 - lean, PI / 2.0 + lean);
            if key == "add-chain-drive" {
                s.painter.extend(Shape::dashed_line(&[way.clone(), vec![way[0]]].concat(), Stroke::new(3.5 * s.scale(), s.skin.muted), 7.0 * s.scale(), 3.0 * s.scale()));
            } else {
                s.painter.add(Shape::closed_line(way, Stroke::new(3.0 * s.scale(), s.skin.muted)));
            }
            if kind == "round" {
                s.disc(a.0, a.1, r);
                s.disc(b.0, b.1, big);
            } else {
                s.wheel(a.0, a.1, r - 3.0, r, 12);
                s.wheel(b.0, b.1, big - 3.0, big, 22);
            }
            s.hole(a.0, a.1, 3.5);
            s.hole(b.0, b.1, 3.5);
            s.size("center_distance", "form-shaft-distance", a, b, UP);
            let fields = if kind == "round" { ["driver_diameter", "driven_diameter"] } else { ["driver_teeth", "driven_teeth"] };
            s.name(s.at(a.0, 80.0), fields[0], "picture-driver", Vec2::ZERO);
            s.name(s.at(b.0, 70.0), fields[1], "picture-driven", Vec2::ZERO);
        }
        "add-cycloidal" => {
            let c = (78.0, 50.0);
            s.disc(c.0, c.1, 46.0);
            s.hole(c.0, c.1, 40.0);
            for i in 0..12 {
                let t = TAU * i as f32 / 12.0;
                s.disc(c.0 + 38.0 * t.cos(), c.1 + 38.0 * t.sin(), 4.0);
            }
            let m = (c.0 + 2.2, c.1);
            s.outline((0..220).map(|i| {
                let t = TAU * i as f32 / 220.0;
                let r = 34.0 - 2.4 * (11.0 * t).cos();
                (m.0 + r * t.cos(), m.1 + r * t.sin())
            }));
            for i in 0..6 {
                let t = TAU * i as f32 / 6.0;
                s.hole(m.0 + 20.0 * t.cos(), m.1 + 20.0 * t.sin(), 5.6);
                s.disc(c.0 + 20.0 * t.cos(), c.1 + 20.0 * t.sin(), 3.2);
            }
            s.disc(m.0, m.1, 9.0);
            s.hole(c.0, c.1, 4.0);
            s.size("diameter", "form-housing", (c.0 - 46.0, 97.0), (c.0 + 46.0, 97.0), UP * 0.0);
            s.name(s.at(134.0, 22.0), "discs", "form-discs", RIGHT);
            s.name(s.at(134.0, 78.0), "bore", "gear-bore", RIGHT);
            s.painter.line_segment([s.at(107.0, 34.0), s.at(133.0, 22.0)], Stroke::new(1.0, s.skin.accent));
            s.painter.line_segment([s.at(82.0, 52.0), s.at(133.0, 78.0)], Stroke::new(1.0, s.skin.accent));
        }
        "add-strain-wave" => {
            let c = (78.0, 50.0);
            s.disc(c.0, c.1, 46.0);
            s.painter.circle_filled(s.at(c.0, c.1), 40.0 * s.scale(), s.skin.background);
            let teeth = |n: usize, root: f32, tip: f32, wave: f32| {
                s.outline((0..n * 4).map(|i| {
                    let t = TAU * (i as f32 + 0.5) / (n * 4) as f32;
                    let r = if i % 4 < 2 { tip } else { root } + wave * (2.0 * t).cos();
                    (c.0 + r * t.cos(), c.1 + r * t.sin())
                }));
            };
            teeth(38, 41.0, 37.5, 0.0);
            teeth(36, 33.0, 36.0, 3.0);
            let oval = |r: f32| (0..60).map(move |i| {
                let t = TAU * i as f32 / 60.0;
                let r = r + 3.0 * (2.0 * t).cos();
                (c.0 + r * t.cos(), c.1 + r * t.sin())
            });
            s.shape(&oval(29.0).collect::<Vec<_>>());
            s.hole(c.0, c.1, 5.0);
            s.size("diameter", "form-ring-outside", (c.0 - 46.0, 97.0), (c.0 + 46.0, 97.0), UP * 0.0);
            s.name(s.at(134.0, 24.0), "wall", "form-cup-wall", RIGHT);
            s.painter.line_segment([s.at(c.0 + 22.0, 29.0), s.at(133.0, 24.0)], Stroke::new(1.0, s.skin.accent));
            s.name(s.at(134.0, 76.0), "bore", "gear-bore", RIGHT);
            s.painter.line_segment([s.at(c.0 + 5.0, 52.0), s.at(133.0, 76.0)], Stroke::new(1.0, s.skin.accent));
        }
        "add-gearbox" => {
            // Seen from the side: wide and narrow gears on their shafts.
            for x in [44.0, 86.0, 142.0] {
                s.block(x - 2.5, 10.0, 5.0, 80.0);
            }
            s.block(33.0, 64.0, 22.0, 14.0);
            s.block(56.0, 64.0, 60.0, 14.0);
            s.block(74.0, 40.0, 24.0, 14.0);
            s.block(99.0, 40.0, 86.0, 14.0);
            s.name(s.at(44.0, 93.0), "motor_rpm", "picture-motor", Vec2::ZERO);
            s.name(s.at(142.0, 14.0), "output_rpm", "picture-output", Vec2::ZERO);
        }
        "add-compound-gear" => {
            // Seen from the side: a wide wheel and a narrow one on it.
            s.block(20.0, 62.0, 110.0, 22.0);
            s.block(52.0, 36.0, 46.0, 26.0);
            for i in 1..11 {
                let x = 20.0 + 10.0 * i as f32;
                s.painter.line_segment([s.at(x, 62.0), s.at(x, 84.0)], Stroke::new(1.0, s.skin.muted));
            }
            for i in 1..5 {
                let x = 52.0 + 9.2 * i as f32;
                s.painter.line_segment([s.at(x, 36.0), s.at(x, 62.0)], Stroke::new(1.0, s.skin.muted));
            }
            s.size("width", "form-tooth-width", (138.0, 62.0), (138.0, 84.0), RIGHT);
            s.size("bore", "gear-bore", (68.0, 26.0), (82.0, 26.0), UP * 1.2);
            s.points_to("teeth_2", "form-wheel-second", (150.0, 34.0), (98.0, 46.0));
            s.points_to("teeth_1", "form-wheel-low", (40.0, 94.0), (30.0, 78.0));
        }
        "add-planetary-gearbox" => {
            // Cut through: the motor below, the output on top.
            s.block(40.0, 30.0, 100.0, 50.0);
            s.block(36.0, 24.0, 108.0, 7.0);
            s.painter.rect_filled(Rect::from_two_pos(s.at(48.0, 34.0), s.at(132.0, 74.0)), 0.0, s.skin.background);
            s.block(52.0, 38.0, 76.0, 9.0);
            s.block(83.0, 8.0, 14.0, 30.0);
            s.block(80.0, 50.0, 20.0, 22.0);
            s.block(52.0, 50.0, 26.0, 20.0);
            s.block(102.0, 50.0, 26.0, 20.0);
            s.block(86.0, 72.0, 8.0, 22.0);
            s.points_to("output", "form-output-shaft", (150.0, 10.0), (97.0, 14.0));
            s.points_to("bore", "form-motor-shaft", (142.0, 92.0), (94.0, 90.0));
            s.points_to("planet_teeth", "form-planet-teeth", (24.0, 58.0), (60.0, 60.0));
            s.points_to("sun_teeth", "form-sun-teeth", (40.0, 92.0), (84.0, 66.0));
        }
        "add-crank" => {
            s.block(28.0, 70.0, 112.0, 10.0);
            s.block(110.0, 56.0, 30.0, 14.0);
            s.painter.rect_filled(Rect::from_two_pos(s.at(118.0, 55.0), s.at(132.0, 81.0)), 0.0, s.skin.background);
            s.painter.add(Shape::line(vec![s.at(118.0, 56.0), s.at(118.0, 80.0)], s.pen()));
            s.painter.add(Shape::line(vec![s.at(132.0, 56.0), s.at(132.0, 80.0)], s.pen()));
            s.block(28.0, 20.0, 26.0, 48.0);
            s.size("radius", "form-crank-reach", (41.0, 90.0), (125.0, 90.0), Vec2::ZERO);
            s.size("knob", "form-crank-knob", (28.0, 12.0), (54.0, 12.0), Vec2::ZERO);
            s.size("knob_length", "form-crank-knob-long", (62.0, 20.0), (62.0, 68.0), RIGHT);
            s.size("bore", "form-on-shaft", (118.0, 48.0), (132.0, 48.0), UP);
            s.size("thickness", "form-crank-arm", (148.0, 70.0), (148.0, 80.0), RIGHT);
        }
        "add-disc-spring" => {
            s.painter.add(Shape::dashed_line(&[s.at(80.0, 22.0), s.at(80.0, 78.0)], Stroke::new(1.0, s.skin.muted), 6.0, 4.0));
            s.shape(&[(20.0, 62.0), (22.0, 70.0), (62.0, 48.0), (60.0, 40.0)]);
            s.shape(&[(140.0, 62.0), (138.0, 70.0), (98.0, 48.0), (100.0, 40.0)]);
            s.size("diameter", "form-outside", (20.0, 86.0), (140.0, 86.0), Vec2::ZERO);
            s.size("hole", "form-hole", (60.0, 24.0), (100.0, 24.0), UP);
            s.size("rise", "form-cone-height", (150.0, 48.0), (150.0, 70.0), RIGHT);
            s.points_to("thickness", "form-strip", (30.0, 30.0), (42.0, 53.0));
        }
        "add-wave-spring" => {
            for (level, flip) in [(62.0, 1.0), (43.0, -1.0), (24.0, 1.0)] {
                let points = (0..=80).map(|i| {
                    let t = i as f32 / 80.0;
                    s.at(24.0 + 112.0 * t, level + 8.0 * flip * (TAU * 3.0 * t).cos())
                });
                s.painter.add(Shape::line(points.collect(), Stroke::new(3.4, s.skin.text)));
            }
            s.size("diameter", "form-outside", (24.0, 86.0), (136.0, 86.0), Vec2::ZERO);
            s.size("rise", "form-wave-height", (146.0, 54.0), (146.0, 70.0), RIGHT);
            s.points_to("thickness", "form-strip", (156.0, 14.0), (134.0, 31.0));
            s.name(s.at(80.0, 8.0), "waves", "form-waves", Vec2::ZERO);
            s.name(s.at(156.0, 36.0), "rings", "form-rings", RIGHT);
        }
        "add-zigzag-spring" => {
            zigzag(s);
            s.size("across", "", (166.0, 22.0), (166.0, 70.0), Vec2::ZERO);
            s.name(s.at(166.0, 77.0), "across", "form-across-it", Vec2::ZERO);
            s.size("length", "form-free-length", (28.0, 91.0), (150.0, 91.0), Vec2::ZERO);
            s.points_to("thickness", "form-strip", (52.0, 10.0), (55.0, 40.0));
            s.name(s.at(112.0, 10.0), "folds", "form-folds", Vec2::ZERO);
        }
        "add-snap-hook" => {
            s.block(14.0, 26.0, 18.0, 52.0);
            s.outline([(32.0, 46.0), (128.0, 46.0), (128.0, 30.0), (134.0, 30.0), (166.0, 48.0), (166.0, 53.0), (32.0, 60.0)].into_iter());
            s.size("length", "form-arm", (32.0, 78.0), (128.0, 78.0), DOWN * 0.8);
            s.size("depth", "form-hook-depth", (120.0, 30.0), (120.0, 46.0), LEFT);
            s.size("thickness", "form-arm-thickness", (42.0, 46.0), (42.0, 60.0), RIGHT);
            s.points_to("hold", "form-hook-hold", (112.0, 12.0), (128.0, 35.0));
            s.points_to("lead", "form-hook-lead", (170.0, 22.0), (150.0, 39.0));
        }
        "add-snap-clip" => {
            let (x, y, r, wall) = (84.0, 48.0, 22.0, 7.0);
            let ring = |r: f32, i: i32| {
                let a = -PI / 2.0 + 0.95 + (TAU - 1.9) * i as f32 / 40.0;
                (x + r * a.cos(), y + r * a.sin())
            };
            s.block(x - 16.0, y + r + 2.0, 32.0, 12.0);
            s.outline((0..=40).map(|i| ring(r, i)).chain((0..=40).rev().map(|i| ring(r + wall, i))));
            s.painter.circle_stroke(s.at(x, y), (r - 1.0) * s.scale(), Stroke::new(1.0, s.skin.muted));
            s.size("bar", "form-clip-bar", (x - r + 1.0, y), (x + r - 1.0, y), DOWN);
            s.size("mouth", "form-clip-mouth", (x - 18.0, 20.0), (x + 18.0, 20.0), UP);
            s.size("wall", "form-clip-wall", (x + r, y + 6.0), (x + r + wall, y + 6.0), RIGHT * 2.0);
        }
        "add-living-hinge" => {
            s.block(18.0, 44.0, 62.0, 18.0);
            s.block(118.0, 44.0, 62.0, 18.0);
            s.block(80.0, 57.0, 38.0, 5.0);
            s.size("leaf", "form-leaf", (18.0, 78.0), (80.0, 78.0), DOWN);
            s.size("gap", "form-web-length", (80.0, 30.0), (118.0, 30.0), UP);
            s.points_to("web", "form-web", (112.0, 88.0), (99.0, 60.0));
            s.size("thickness", "form-leaf-thickness", (150.0, 44.0), (150.0, 62.0), UP * 2.2);
        }
        "joint-ball" => {
            s.block(20.0, 40.0, 72.0, 44.0);
            s.hole(84.0, 50.0, 24.0);
            s.painter.rect_filled(Rect::from_two_pos(s.at(94.0, 20.0), s.at(110.0, 80.0)), 0.0, s.skin.background);
            s.block(100.0, 45.0, 40.0, 10.0);
            s.disc(84.0, 50.0, 20.0);
            s.block(140.0, 34.0, 30.0, 32.0);
            s.size("diameter", "form-ball", (84.0, 30.0), (84.0, 70.0), Vec2::ZERO);
            s.name(s.at(46.0, 92.0), "socket_part", "form-socket-part", UP);
            s.name(s.at(156.0, 76.0), "ball_part", "form-ball-part", DOWN);
            s.name(s.at(120.0, 34.0), "stem_diameter", "form-stem", UP);
        }
        _ => {}
    }
}

/// Components, parts for shafts and shapes that carry loads.
fn components<'a>(s: &Sheet, key: &str, said: &dyn Fn(&str) -> &'a str) {
    const NONE: Vec2 = Vec2::ZERO;
    let line = |points: &[(f32, f32)], pen: Stroke| s.painter.add(Shape::line(points.iter().map(|p| s.at(p.0, p.1)).collect(), pen));
    let clear = |x: f32, y: f32, w: f32, h: f32| {
        s.painter.rect_filled(Rect::from_two_pos(s.at(x, y), s.at(x + w, y + h)), 0.0, s.skin.background);
        for x in [x, x + w] {
            line(&[(x, y), (x, y + h)], s.pen());
        }
    };
    let thin = Stroke::new(1.0, s.skin.muted);
    let dashes = |a: (f32, f32), b: (f32, f32)| s.painter.extend(Shape::dashed_line(&[s.at(a.0, a.1), s.at(b.0, b.1)], thin, 5.0, 3.0));
    match key {
        "add-bearing" | "add-linear-bearing" | "add-magnet" => {
            // Standing on the plate, or cut through in the wall that holds it.
            let (round, face) = (key != "add-magnet", said("mount") == "face");
            let tall: f32 = if key == "add-linear-bearing" { 38.0 } else if round { 20.0 } else { 14.0 };
            let top = if face { 36.0 } else { 80.0 - tall };
            if face {
                s.block(20.0, top, 160.0, 54.0);
                clear(66.0, top - 1.0, 68.0, tall + 3.0);
                line(&[(66.0, top + tall + 2.0), (134.0, top + tall + 2.0)], s.pen());
                if round {
                    clear(80.0, top + tall + 2.0, 40.0, 52.0 - tall);
                }
                s.name(s.at(42.0, 78.0), "body", "form-holder", NONE);
            } else {
                s.block(20.0, 80.0, 160.0, 8.0);
            }
            s.block(68.0, top, 64.0, tall);
            if round {
                clear(88.0, top, 24.0, tall);
            }
            s.name(s.at(100.0, 16.0), "component", if key == "add-magnet" { "form-magnet" } else if round && tall < 30.0 { "form-bearing" } else { "form-linear-bearing" }, NONE);
        }
        "add-pulley" => {
            let kind = said("kind");
            s.block(70.0, 70.0, 36.0, 22.0);
            if kind == "gt2" {
                s.block(48.0, 28.0, 80.0, 42.0);
                for i in 0..9 {
                    let x = 48.0 + 8.0 * i as f32;
                    line(&[(x + 4.0, 32.0), (x + 4.0, 66.0)], s.pen());
                }
                s.block(42.0, 66.0, 92.0, 5.0);
                s.block(42.0, 27.0, 92.0, 5.0);
                s.name(s.at(88.0, 14.0), "teeth", "gear-teeth", NONE);
                s.size("belt_width", "form-belt-width", (142.0, 32.0), (142.0, 66.0), RIGHT);
            } else {
                let deep = if kind == "v" { [(134.0, 28.0), (134.0, 34.0), (114.0, 44.0), (114.0, 54.0), (134.0, 64.0), (134.0, 70.0)] } else { [(134.0, 28.0), (134.0, 36.0), (120.0, 42.0), (120.0, 56.0), (134.0, 62.0), (134.0, 70.0)] };
                let left = deep.iter().rev().map(|p| (176.0 - p.0, p.1));
                s.outline(deep.iter().copied().chain(left));
                s.size("diameter", "label-diameter", (42.0, 20.0), (134.0, 20.0), UP * 0.0);
                s.size("belt_width", "form-belt-width", (142.0, 34.0), (142.0, 64.0), RIGHT);
            }
            dashes((80.0, 24.0), (80.0, 94.0));
            dashes((96.0, 24.0), (96.0, 94.0));
            s.name(s.at(34.0, 82.0), "bore", "form-on-shaft", NONE);
            line(&[(48.0, 84.0), (80.0, 84.0)], thin);
        }
        "add-belt" => {
            s.disc(48.0, 50.0, 14.0);
            s.disc(142.0, 50.0, 30.0);
            line(&[(45.0, 34.0), (138.0, 18.0)], Stroke::new(3.0, s.skin.text));
            line(&[(45.0, 66.0), (138.0, 82.0)], Stroke::new(3.0, s.skin.text));
            let arc = |x: f32, r: f32, from: f32, to: f32| (0..=24).map(|i| from + (to - from) * i as f32 / 24.0).map(|a| (x + r * a.cos(), 50.0 + r * a.sin())).collect::<Vec<_>>();
            line(&arc(48.0, 16.5, PI * 0.55, PI * 1.45), Stroke::new(3.0, s.skin.text));
            line(&arc(142.0, 32.5, -PI * 0.54, PI * 0.54), Stroke::new(3.0, s.skin.text));
            s.hole(48.0, 50.0, 3.0);
            s.hole(142.0, 50.0, 3.0);
            s.size("centre_distance", "form-shafts-apart", (51.0, 50.0), (139.0, 50.0), UP);
            s.name(s.at(40.0, 86.0), "teeth_1", "form-teeth-first", NONE);
            s.name(s.at(142.0, 66.0), "teeth_2", "form-teeth-second", NONE);
        }
        "add-knob" => {
            s.outline((0..84).map(|i| {
                let a = TAU * i as f32 / 84.0;
                let r = 33.0 + 4.0 * (a * 7.0).cos();
                (58.0 + r * a.cos(), 50.0 + r * a.sin())
            }));
            s.name(s.at(58.0, 50.0), "grips", "form-grips", NONE);
            s.block(116.0, 26.0, 60.0, 46.0);
            if said("hold") == "shaft" {
                clear(138.0, 40.0, 16.0, 32.0);
                line(&[(138.0, 40.0), (154.0, 40.0)], s.pen());
                s.name(s.at(146.0, 84.0), "bore", "form-on-shaft", NONE);
            } else {
                clear(140.0, 26.0 + 12.0, 12.0, 34.0);
                clear(134.0, 56.0, 24.0, 16.0);
                s.name(s.at(146.0, 84.0), "screw", "form-screw", NONE);
            }
            s.size("height", "label-height", (182.0, 26.0), (182.0, 72.0), NONE);
            s.size("diameter", "label-diameter", (116.0, 18.0), (176.0, 18.0), UP * 0.0);
        }
        "add-collar" => {
            if said("kind") == "clamp" {
                s.block(66.0, 6.0, 12.0, 24.0);
                s.block(86.0, 6.0, 12.0, 24.0);
            }
            s.disc(82.0, 56.0, 34.0);
            s.hole(82.0, 56.0, 16.0);
            if said("kind") == "clamp" {
                s.painter.rect_filled(Rect::from_two_pos(s.at(79.0, 5.0), s.at(85.0, 44.0)), 0.0, s.skin.background);
                line(&[(56.0, 16.0), (108.0, 16.0)], Stroke::new(3.0, s.skin.muted));
                s.name(s.at(116.0, 16.0), "screw", "form-screw", RIGHT);
            } else {
                line(&[(82.0, 18.0), (82.0, 39.0)], Stroke::new(4.0, s.skin.muted));
                s.name(s.at(90.0, 12.0), "screw", "form-screw", RIGHT);
            }
            s.size("bore", "form-on-shaft", (66.0, 56.0), (98.0, 56.0), DOWN * 0.0);
            s.size("outer", "form-outer", (124.0, 22.0), (124.0, 90.0), RIGHT);
        }
        "add-coupler" => {
            s.block(56.0, 14.0, 60.0, 74.0);
            clear(76.0, 50.0, 20.0, 38.0);
            clear(70.0, 14.0, 32.0, 36.0);
            line(&[(70.0, 50.0), (102.0, 50.0)], s.pen());
            if said("kind") == "flexible" {
                for (i, y) in [44.0, 51.0, 58.0].into_iter().enumerate() {
                    let x = if i % 2 == 0 { 55.0 } else { 70.0 };
                    s.painter.rect_filled(Rect::from_two_pos(s.at(x, y), s.at(x + 47.0, y + 3.0)), 0.0, s.skin.accent);
                }
            }
            for y in [24.0, 78.0] {
                line(&[(116.0, y), (100.0, y)], Stroke::new(4.0, s.skin.muted));
            }
            s.name(s.at(48.0, 28.0), "bore_2", "form-shaft-second", LEFT);
            s.name(s.at(48.0, 74.0), "bore_1", "form-shaft-first", LEFT);
            s.size("length", "label-length", (126.0, 14.0), (126.0, 88.0), RIGHT);
        }
        "add-hub" => {
            s.block(30.0, 66.0, 110.0, 14.0);
            s.block(60.0, 26.0, 50.0, 40.0);
            clear(74.0, 26.0, 22.0, 54.0);
            for x in [40.0, 122.0] {
                clear(x, 66.0, 8.0, 14.0);
            }
            s.size("flange", "form-flange", (30.0, 90.0), (140.0, 90.0), UP * 0.0);
            s.size("hub", "form-neck", (60.0, 18.0), (110.0, 18.0), UP * 0.0);
            s.size("height", "label-height", (150.0, 26.0), (150.0, 80.0), RIGHT);
            s.name(s.at(24.0, 50.0), "screws", "form-screws", RIGHT);
        }
        "add-foot" => {
            s.shape(&[(50.0, 76.0), (150.0, 76.0), (138.0, 32.0), (62.0, 32.0)]);
            clear(92.0, 32.0, 16.0, 44.0);
            clear(84.0, 50.0, 32.0, 26.0);
            s.size("diameter", "form-sole", (50.0, 86.0), (150.0, 86.0), UP * 0.0);
            s.size("height", "label-height", (160.0, 32.0), (160.0, 76.0), RIGHT);
            s.name(s.at(100.0, 20.0), "screw", "form-screw", NONE);
        }
        "add-handle" => {
            s.block(14.0, 78.0, 160.0, 6.0);
            line(&[(40.0, 78.0), (40.0, 48.0), (52.0, 34.0), (136.0, 34.0), (148.0, 48.0), (148.0, 78.0)], Stroke::new(14.0 * s.scale(), s.skin.text));
            line(&[(40.0, 77.0), (40.0, 48.0), (52.0, 34.0), (136.0, 34.0), (148.0, 48.0), (148.0, 77.0)], Stroke::new(14.0 * s.scale() - 2.8, s.fill()));
            for x in [40.0, 148.0] {
                line(&[(x, 58.0), (x, 90.0)], Stroke::new(3.0, s.skin.muted));
            }
            s.size("span", "form-screw-gap", (40.0, 66.0), (148.0, 66.0), UP);
            s.size("height", "form-stands-out", (166.0, 27.0), (166.0, 78.0), LEFT * 0.0);
            s.name(s.at(94.0, 16.0), "thickness", "form-bow-thick", NONE);
        }
        "add-cable-clip" => {
            s.block(14.0, 78.0, 160.0, 6.0);
            s.disc(68.0, 48.0, 30.0);
            s.hole(68.0, 48.0, 22.0);
            s.block(88.0, 68.0, 60.0, 10.0);
            s.painter.rect_filled(Rect::from_two_pos(s.at(58.0, 14.0), s.at(78.0, 32.0)), 0.0, s.skin.background);
            line(&[(120.0, 58.0), (120.0, 92.0)], Stroke::new(4.0, s.skin.muted));
            s.size("cable", "form-cable", (46.0, 48.0), (90.0, 48.0), DOWN);
            s.name(s.at(128.0, 54.0), "screw", "form-screw", RIGHT);
            s.name(s.at(32.0, 24.0), "wall", "label-wall", NONE);
        }
        "add-beam" => {
            let (x, y, w, h, t) = (62.0, 18.0, 56.0, 64.0, 10.0);
            match said("section") {
                "l" => { s.block(x, y, t, h); s.block(x, y + h - t, w, t) }
                "t" => { s.block(x + w / 2.0 - t / 2.0, y, t, h); s.block(x, y, w, t) }
                "u" => { s.block(x, y, t, h); s.block(x + w - t, y, t, h); s.block(x, y + h - t, w, t) }
                "round_tube" => { s.disc(x + w / 2.0, 50.0, w / 2.0 + 3.0); s.hole(x + w / 2.0, 50.0, w / 2.0 - t + 2.0) }
                "box" => { s.block(x, y, w, h); s.painter.rect(Rect::from_two_pos(s.at(x + t, y + t), s.at(x + w - t, y + h - t)), 0.0, s.skin.background, s.pen(), egui::StrokeKind::Middle); }
                "solid" => s.block(x, y, w, h),
                _ => { s.block(x + w / 2.0 - t / 2.0, y, t, h); s.block(x, y, w, t); s.block(x, y + h - t, w, t) }
            }
            if said("section") == "round_tube" {
                s.size("width", "form-width-or-tube", (59.0, 90.0), (121.0, 90.0), NONE);
            } else {
                s.size("width", "form-width-or-tube", (x, 90.0), (x + w, 90.0), NONE);
                s.size("height", "label-height", (x - 10.0, y), (x - 10.0, y + h), LEFT);
            }
            if said("section") != "solid" {
                s.name(s.at(126.0, 28.0), "wall", "label-wall", RIGHT);
            }
        }
        "add-corner-bracket" => {
            s.block(22.0, 14.0, 24.0, 76.0);
            s.block(46.0, 66.0, 130.0, 24.0);
            s.block(46.0, 14.0, 8.0, 52.0);
            s.block(46.0, 58.0, 60.0, 8.0);
            s.shape(&[(54.0, 58.0), (54.0, 20.0), (60.0, 20.0), (100.0, 54.0), (100.0, 58.0)]);
            s.name(s.at(150.0, 78.0), "profile", "form-profile", NONE);
            s.size("leg", "form-bracket-leg", (46.0, 8.0), (106.0, 8.0), RIGHT * 7.0);
            s.name(s.at(112.0, 50.0), "thickness", "gear-thickness", RIGHT);
        }
        "add-gusset" => {
            s.block(76.0, 8.0, 12.0, 66.0);
            s.block(76.0, 74.0, 110.0, 12.0);
            if said("kind") == "curved" {
                let mut points: Vec<(f32, f32)> = (0..=16).map(|i| PI / 2.0 * i as f32 / 16.0).map(|a| (142.0 - 54.0 * a.sin(), 20.0 + 54.0 * a.cos())).collect();
                points.push((88.0, 74.0));
                s.outline(points.into_iter());
            } else {
                s.shape(&[(88.0, 74.0), (142.0, 74.0), (88.0, 20.0)]);
            }
            s.size("length", "form-along-first", (88.0, 93.0), (142.0, 93.0), LEFT * 6.0);
            s.size("height", "form-along-second", (68.0, 20.0), (68.0, 74.0), LEFT);
            s.name(s.at(170.0, 64.0), "first", "form-face-first", NONE);
            s.name(s.at(122.0, 14.0), "second", "form-face-second", NONE);
        }
        "add-truss" => {
            s.block(20.0, 22.0, 150.0, 7.0);
            s.block(20.0, 73.0, 150.0, 7.0);
            for i in 0..4 {
                let x = 23.0 + 36.0 * i as f32;
                line(&[(x, 74.0), (x + 18.0, 28.0), (x + 36.0, 74.0)], Stroke::new(6.0 * s.scale(), s.skin.muted));
            }
            s.block(20.0, 22.0, 6.0, 58.0);
            s.block(164.0, 22.0, 6.0, 58.0);
            s.size("length", "label-length", (20.0, 90.0), (170.0, 90.0), NONE);
            s.size("height", "label-height", (180.0, 22.0), (180.0, 80.0), LEFT * 0.0);
            s.name(s.at(95.0, 12.0), "bar", "form-truss-bar", NONE);
        }
        "add-pattern" => {
            s.block(8.0, 14.0, 110.0, 72.0);
            let hexagon = said("pattern") == "hexagon";
            let cell = |x: f32, y: f32, n: usize, r: f32, turn: f32| {
                let points = (0..n).map(|i| turn + TAU * i as f32 / n as f32).map(|a| s.at(x + r * a.cos(), y + r * a.sin())).collect();
                s.painter.add(Shape::convex_polygon(points, s.skin.background, Stroke::new(1.0, s.skin.text)));
            };
            for row in 0..3 {
                for col in 0..if hexagon { 5 } else { 8 } {
                    if hexagon {
                        let x = 25.0 + 18.0 * col as f32 + if row % 2 == 1 { 9.0 } else { 0.0 };
                        if x < 108.0 {
                            cell(x, 34.0 + 16.0 * row as f32, 6, 8.6, PI / 6.0);
                        }
                    } else {
                        let up = (row + col) % 2 == 0;
                        cell(21.0 + 12.0 * col as f32, 32.0 + 19.0 * row as f32 + if up { 1.6 } else { -1.6 }, 3, 8.2, if up { -PI / 2.0 } else { PI / 2.0 });
                    }
                }
            }
            s.name(s.at(124.0, 28.0), "cell", "form-cell", RIGHT);
            s.name(s.at(124.0, 50.0), "rib", "form-rib", RIGHT);
            s.name(s.at(124.0, 72.0), "edge", "form-edge", RIGHT);
        }
        _ => {}
    }
}
/// A coil lying down, with flat rings or hooks at its ends.
fn coil(s: &Sheet, hooks: bool) {
    let turns = if hooks { 9.0 } else { 6.0 };
    let points = (0..=200).map(|i| {
        let t = i as f32 / 200.0;
        s.at(40.0 + 100.0 * t, 46.0 - 22.5 * (TAU * turns * t).cos())
    });
    s.painter.add(Shape::line(points.collect(), Stroke::new(3.4, s.skin.text)));
    for (x, way) in [(40.0, -1.0), (140.0, 1.0)] {
        let end: Vec<Pos2> = if hooks {
            // From the edge of the coil to its middle and round.
            (0..=24).map(|i| {
                let a = -PI / 2.0 + PI * 1.45 * i as f32 / 24.0;
                s.at(x + way * 11.0 * (a.cos() + 0.1), 46.0 + 11.0 * a.sin())
            }).collect()
        } else {
            vec![s.at(x, 22.0), s.at(x, 70.0)]
        };
        s.painter.add(Shape::line(end, Stroke::new(3.4, s.skin.text)));
    }
}

/// A strip in a block, and how far it is bent.
fn leaf(s: &Sheet) {
    s.block(20.0, 20.0, 20.0, 44.0);
    s.block(40.0, 38.0, 110.0, 7.0);
    let bent = (0..=20).map(|i| {
        let t = i as f32 / 20.0;
        s.at(40.0 + 110.0 * t, 42.0 + 26.0 * t * t)
    });
    s.painter.add(Shape::line(bent.collect(), Stroke::new(1.4, s.skin.muted)));
}

/// A strip that goes to and fro between two pads.
fn zigzag(s: &Sheet) {
    s.block(28.0, 22.0, 6.0, 48.0);
    s.block(144.0, 22.0, 6.0, 48.0);
    let (first, pitch, folds) = (55.0, 17.0, 4);
    let mut points = vec![(34.0, 46.0), (first, 46.0)];
    for i in 0..=folds {
        let x = first + pitch * i as f32;
        let side = if i % 2 == 0 { 1.0 } else { -1.0 };
        points.push((x, 46.0 + if i == folds { 0.0 } else { side * 14.0 }));
        if i < folds {
            points.extend((1..8).map(|k| {
                let a = PI * k as f32 / 8.0;
                (x + pitch / 2.0 * (1.0 - a.cos()), 46.0 + side * (14.0 + pitch / 2.0 * a.sin()))
            }));
            points.push((x + pitch, 46.0 + side * 14.0));
        }
    }
    points.push((144.0, 46.0));
    s.painter.add(Shape::line(points.iter().map(|p| s.at(p.0, p.1)).collect(), Stroke::new(3.4, s.skin.text)));
}
