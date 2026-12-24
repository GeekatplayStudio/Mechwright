//! Text as geometry: glyph outlines from a TrueType/OpenType font.

use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::Vec2;
use ttf_parser::{Face, OutlineBuilder};

use crate::profile::signed_area;
use crate::{KernelError, Result, positive};

/// Supplies font file bytes by family name; the app decides where they live.
pub trait FontProvider {
    fn font(&self, family: &str) -> Option<std::sync::Arc<Vec<u8>>>;
}

/// A provider with no fonts, for documents that contain no text.
pub struct NoFonts;

impl FontProvider for NoFonts {
    fn font(&self, _: &str) -> Option<std::sync::Arc<Vec<u8>>> {
        None
    }
}

struct Flattener {
    contours: Vec<Vec<Vec2>>,
    cur: Vec<Vec2>,
    last: Vec2,
    /// Segments per curve; low on purpose to keep meshes light.
    steps: u32,
    scale: f64,
    dx: f64,
}

impl Flattener {
    fn pt(&self, x: f32, y: f32) -> Vec2 {
        Vec2::new(x as f64 * self.scale + self.dx, y as f64 * self.scale)
    }
}

impl OutlineBuilder for Flattener {
    fn move_to(&mut self, x: f32, y: f32) {
        self.close();
        self.last = self.pt(x, y);
        self.cur.push(self.last);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.last = self.pt(x, y);
        self.cur.push(self.last);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (p0, p1, p2) = (self.last, self.pt(x1, y1), self.pt(x, y));
        for i in 1..=self.steps {
            let t = i as f64 / self.steps as f64;
            let u = 1.0 - t;
            self.cur.push(Vec2::new(
                u * u * p0.x + 2.0 * u * t * p1.x + t * t * p2.x,
                u * u * p0.y + 2.0 * u * t * p1.y + t * t * p2.y,
            ));
        }
        self.last = p2;
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (p0, p1, p2, p3) = (self.last, self.pt(x1, y1), self.pt(x2, y2), self.pt(x, y));
        for i in 1..=self.steps {
            let t = i as f64 / self.steps as f64;
            let u = 1.0 - t;
            let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            self.cur.push(Vec2::new(
                a * p0.x + b * p1.x + c * p2.x + d * p3.x,
                a * p0.y + b * p1.y + c * p2.y + d * p3.y,
            ));
        }
        self.last = p3;
    }

    fn close(&mut self) {
        if self.cur.len() >= 3 {
            self.contours.push(std::mem::take(&mut self.cur));
        } else {
            self.cur.clear();
        }
    }
}

/// Outline of one line of text, `size` millimetres tall (cap to baseline is
/// roughly 0.7 of that), starting at the origin and running along +X.
pub fn text_section(text: &str, font: &[u8], size: f64, curve_steps: u32) -> Result<CrossSection> {
    positive("text size", size)?;
    let face = Face::parse(font, 0).map_err(|e| KernelError::Font(e.to_string()))?;
    let scale = size / face.units_per_em() as f64;
    let mut fl = Flattener {
        contours: Vec::new(),
        cur: Vec::new(),
        last: Vec2::new(0.0, 0.0),
        steps: curve_steps.clamp(1, 16),
        scale,
        dx: 0.0,
    };
    let mut glyph_sections = Vec::new();
    let mut prev = None;
    for ch in text.chars() {
        let Some(id) = face.glyph_index(ch).or_else(|| face.glyph_index('?')) else {
            continue;
        };
        if let Some(p) = prev {
            // Kerning tables are optional; ignore when absent.
            if let Some(kern) = face.tables().kern {
                for st in kern.subtables.into_iter().filter(|s| s.horizontal && !s.variable) {
                    if let Some(k) = st.glyphs_kerning(p, id) {
                        fl.dx += k as f64 * scale;
                    }
                }
            }
        }
        let start = fl.contours.len();
        face.outline_glyph(id, &mut fl);
        fl.close();
        let mut glyph: Vec<Vec<Vec2>> = fl.contours.drain(start..).collect();
        if !glyph.is_empty() {
            // Fonts disagree on winding. Make the largest contour positive and
            // keep the others relative to it, so holes stay holes.
            let biggest = glyph
                .iter()
                .map(|c| signed_area(c))
                .max_by(|a, b| a.abs().total_cmp(&b.abs()))
                .unwrap_or(0.0);
            if biggest < 0.0 {
                glyph.iter_mut().for_each(|c| c.reverse());
            }
            glyph_sections.push(CrossSection::new(glyph));
        }
        fl.dx += face.glyph_hor_advance(id).unwrap_or(0) as f64 * scale;
        prev = Some(id);
    }
    if glyph_sections.is_empty() {
        return Err(KernelError::InvalidDimension("the text has no visible characters".into()));
    }
    Ok(CrossSection::batch_boolean(&glyph_sections, manifold_rust::types::OpType::Add))
}
