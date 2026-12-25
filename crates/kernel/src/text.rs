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

/// How raised text is finished beyond its plain outline.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct TextStyle {
    /// Width of the slope cut along the front edges, mm.
    pub bevel: f64,
    /// Radius that corners of the letters are rounded to, mm.
    pub round: f64,
    /// Makes every stroke thicker (or thinner when negative) by this much
    /// on each side, mm.
    pub weight: f64,
    /// Bend of the whole line, degrees: about X it curls from bottom to
    /// top, about Y it wraps as round a column, about Z it arches in its
    /// own plane.
    pub bend: [f64; 3],
}

impl TextStyle {
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }
}

/// Split every edge of an outline until none is longer than `longest`, so
/// that a bend has points to move.
fn resample(cs: &CrossSection, longest: f64) -> CrossSection {
    let polys = cs.to_polygons().into_iter().map(|poly| {
        let mut out = Vec::with_capacity(poly.len());
        for i in 0..poly.len() {
            let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
            let len = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
            let n = ((len / longest).ceil() as usize).clamp(1, 400);
            out.extend((0..n).map(|k| {
                let t = k as f64 / n as f64;
                Vec2::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
            }));
        }
        out
    }).collect();
    CrossSection::new(polys)
}

/// Raise an outline (already centred on the origin) to `height` with the
/// finish asked for. The result rests on Z = 0.
pub fn styled(cs: &CrossSection, height: f64, style: &TextStyle) -> Result<manifold_rust::manifold::Manifold> {
    use manifold_rust::linalg::Vec3;
    use manifold_rust::manifold::Manifold;
    let bad = |text: &str| KernelError::InvalidDimension(text.into());
    let height = positive("height", height)?;
    if style.bevel < 0.0 || style.round < 0.0 {
        return Err(bad("bevel and roundness cannot be negative"));
    }
    let mut cs = cs.clone();
    if style.weight != 0.0 {
        cs = cs.offset_with_params(style.weight, 1, 2.0, 12);
    }
    if style.round > 0.0 {
        // In and out rounds the outer corners, out and in the inner ones.
        cs = cs.offset_with_params(-style.round, 1, 2.0, 12).offset_with_params(style.round, 1, 2.0, 12);
        cs = cs.offset_with_params(style.round, 1, 2.0, 12).offset_with_params(-style.round, 1, 2.0, 12);
    }
    if cs.is_empty() {
        return Err(bad("nothing is left of the letters: the roundness or the thinning is more than half a stroke"));
    }
    let b = cs.bounds();
    let (wide, tall) = (b.max.x - b.min.x, b.max.y - b.min.y);
    let bends = style.bend.map(|d| d.clamp(-360.0, 360.0).to_radians());
    // Radius of each bend; none when it is not asked for.
    let radius = |extent: f64, angle: f64| (angle.abs() > 1e-6).then(|| extent / angle);
    let (rx, ry, rz) = (radius(tall, bends[0]), radius(wide, bends[1]), radius(wide, bends[2]));
    if rz.is_some_and(|r| r.abs() <= tall / 2.0 + 0.01) || ry.is_some_and(|r| r < 0.0 && -r <= height + 0.01) || rx.is_some_and(|r| r < 0.0 && -r <= height + 0.01) {
        return Err(bad("the bend is too tight for letters of this size: use a smaller angle"));
    }
    // One point at least every 6 degrees of bend.
    let fine = [rx, ry, rz].iter().flatten().map(|r| r.abs() * 6.0f64.to_radians()).fold(f64::MAX, f64::min).max(0.3);
    let prepare = |c: &CrossSection| if fine < f64::MAX { resample(c, fine) } else { c.clone() };
    let pull = |c: &CrossSection, h: f64, z: f64| Manifold::extrude(&prepare(c).to_polygons(), h, 0, 0.0, Vec2::new(1.0, 1.0)).translate(Vec3::new(0.0, 0.0, z));
    let bevel = style.bevel.min(height * 0.9);
    let mut solid = pull(&cs, height - bevel, 0.0);
    if bevel > 0.0 {
        // Steps as fine as a printed layer, each a little further in.
        let steps = ((bevel / 0.2).ceil() as usize).clamp(1, 12);
        let thick = bevel / steps as f64;
        for k in 0..steps {
            let layer = cs.offset_with_params(-bevel * (k as f64 + 0.5) / steps as f64, 2, 2.0, 0);
            if !layer.is_empty() {
                solid = solid.union(&pull(&layer, thick, height - bevel + thick * k as f64));
            }
        }
    }
    if fine < f64::MAX {
        solid = solid.warp(|v: &mut Vec3| {
            if let Some(r) = rz {
                let (a, reach) = (v.x / r, r + v.y);
                v.x = reach * a.sin();
                v.y = reach * a.cos() - r;
            }
            if let Some(r) = ry {
                let (a, reach) = (v.x / r, r + v.z);
                v.x = reach * a.sin();
                v.z = reach * a.cos() - r;
            }
            if let Some(r) = rx {
                let (a, reach) = (v.y / r, r + v.z);
                v.y = reach * a.sin();
                v.z = reach * a.cos() - r;
            }
        });
        let low = solid.bounding_box().min.z;
        solid = solid.translate(Vec3::new(0.0, 0.0, -low));
    }
    Ok(solid)
}
