//! Small drawings with the names of the sizes on them, for forms where the
//! words alone are not enough. The size being changed is lit.

use std::f32::consts::{PI, TAU};

use eframe::egui::{self, Align2, Color32, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2};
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
    draw(&s, key, v.get("kind").and_then(Value::as_str).unwrap_or(""));
    ui.add_space(4.0);
}

pub fn has(key: &str) -> bool {
    matches!(key, "add-planetary" | "add-boss" | "add-insert" | "add-pin-hinge" | "add-dovetail" | "add-cam" | "add-cam-follower" | "add-ratchet" | "add-geneva" | "add-escapement" | "add-four-bar" | "add-crank-slider" | "add-spring" | "joint-ball")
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
            } else {
                s.block(115.0, 45.0, 56.0, 14.0);
                s.size("length", "label-length", (115.0, 72.0), (171.0, 72.0), DOWN);
                s.size("width", "label-width", (179.0, 45.0), (179.0, 59.0), UP * 2.0);
            }
            s.hole(at.0, at.1, 4.0);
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
        "add-spring" => match kind {
            "coil" => {
                let points = (0..=160).map(|i| {
                    let t = i as f32 / 160.0;
                    s.at(40.0 + 100.0 * t, 50.0 - 26.0 * (TAU * 6.0 * t).cos())
                });
                s.painter.add(Shape::line(points.collect(), Stroke::new(3.0, s.skin.text)));
                s.size("coil_diameter", "form-coil", (152.0, 24.0), (152.0, 76.0), RIGHT);
                s.name(s.at(90.0, 90.0), "turns", "form-turns", DOWN);
            }
            "spiral" => {
                let points = (0..=200).map(|i| {
                    let t = i as f32 / 200.0;
                    let (a, r) = (TAU * 4.0 * t, 6.0 + 34.0 * t);
                    s.at(76.0 + r * a.cos(), 50.0 + r * a.sin())
                });
                s.painter.add(Shape::line(points.collect(), Stroke::new(2.4, s.skin.text)));
                s.name(s.at(124.0, 30.0), "length", "form-strip-length", RIGHT);
                s.name(s.at(124.0, 70.0), "thickness", "form-strip", RIGHT);
            }
            _ => {
                s.block(20.0, 20.0, 20.0, 60.0);
                s.block(40.0, 38.0, 110.0, 7.0);
                s.painter.add(Shape::line((0..=20).map(|i| {
                    let t = i as f32 / 20.0;
                    s.at(40.0 + 110.0 * t, 42.0 + 26.0 * t * t)
                }).collect(), Stroke::new(1.4, s.skin.muted)));
                s.size("length", "form-strip-length", (40.0, 26.0), (150.0, 26.0), UP);
                s.size("movement", "form-movement", (158.0, 41.0), (158.0, 68.0), RIGHT);
                s.size("thickness", "form-strip", (70.0, 38.0), (70.0, 45.0), DOWN * 2.0);
            }
        },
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
