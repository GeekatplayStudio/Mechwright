//! Outlines of things that lie on a sheet of paper, taken from a photo.
//!
//! The sheet gives the scale: its four corners are found in the photo, and
//! what lies on it is seen as if from straight above, in millimetres. How
//! bright the bare paper is differs from place to place, so it is estimated
//! all over the sheet first; what differs from it is a thing. Distances from
//! the things then give smooth outlines with the room that was asked for.
//!
//! A thing that stands high is seen larger than it is, the more so the
//! nearer the camera. Nothing here corrects that.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use glam::{DMat3, DVec2, DVec3};
use image::{DynamicImage, ImageDecoder, ImageReader};

use crate::{KernelError, Result};

/// Points of the flattened sheet for each millimetre.
const FINE: f64 = 4.0;
/// Along its edges the sheet is not looked at, mm.
const EDGE: f64 = 2.0;
/// The smallest thing that counts, mm².
const SMALL: f64 = 40.0;
/// How much a thing differs from bare paper at least, as a part of its
/// brightness: more than a soft shadow does.
const LEAST: f64 = 0.19;
/// How much it changes at a sharp edge, from one place to the next.
const SHARP: f32 = 0.03;
/// What part of that is enough where a line goes on from a sharp edge.
const WEAK: f32 = 0.4;
/// The longer side of a photo that is worked with, in pixels.
const MOST: u32 = 3000;

/// Sheets of paper by name, mm, the shorter side first.
pub const SHEETS: [(&str, [f64; 2]); 4] = [("a4", [210.0, 297.0]), ("letter", [215.9, 279.4]), ("a3", [297.0, 420.0]), ("tabloid", [279.4, 431.8])];

fn bad(text: impl Into<String>) -> KernelError {
    KernelError::InvalidDimension(text.into())
}

/// A photo, upright.
pub struct Photo {
    pub width: usize,
    pub height: usize,
    /// Red, green and blue, row by row.
    pub rgb: Vec<u8>,
}

/// The photos that were read last, the newest at the end, and each file as it
/// was then.
type Kept = (PathBuf, Option<SystemTime>, Arc<Photo>);
static LAST: Mutex<Vec<Kept>> = Mutex::new(Vec::new());

impl Photo {
    /// Read a photo. The last ones are kept, as they are looked at again
    /// with every setting that is changed.
    pub fn open(path: &Path) -> Result<Arc<Photo>> {
        let time = std::fs::metadata(path).map_err(|e| bad(format!("the photo cannot be read: {e}")))?.modified().ok();
        let kept = || LAST.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, _, photo)) = kept().iter().find(|k| k.0 == path && k.1 == time) {
            return Ok(photo.clone());
        }
        let unread = |e: &dyn std::fmt::Display| bad(format!("this photo cannot be read: use a JPEG, PNG or WebP file ({e})"));
        let reader = ImageReader::open(path).and_then(ImageReader::with_guessed_format).map_err(|e| unread(&e))?;
        let mut decoder = reader.into_decoder().map_err(|e| unread(&e))?;
        // Phones keep the picture as the camera was held, with a note.
        let turned = decoder.orientation().ok();
        let mut picture = DynamicImage::from_decoder(decoder).map_err(|e| unread(&e))?;
        if let Some(o) = turned {
            picture.apply_orientation(o);
        }
        if picture.width().max(picture.height()) > MOST {
            picture = picture.thumbnail(MOST, MOST);
        }
        let rgb = picture.to_rgb8();
        let photo = Arc::new(Photo { width: rgb.width() as usize, height: rgb.height() as usize, rgb: rgb.into_raw() });
        if photo.width < 200 || photo.height < 200 {
            return Err(bad("the photo is too small: it needs at least 200 pixels each way"));
        }
        let mut last = kept();
        last.retain(|k| k.0 != path);
        last.push((path.to_path_buf(), time, photo.clone()));
        if last.len() > 3 {
            last.remove(0);
        }
        Ok(photo)
    }

    /// A photo that has been read already: for a window that must not wait.
    pub fn ready(path: &Path) -> Option<Arc<Photo>> {
        let last = LAST.try_lock().ok()?;
        last.iter().find(|l| l.0 == path).map(|l| l.2.clone())
    }

    fn pixel(&self, x: usize, y: usize) -> [f64; 3] {
        let i = 3 * (y * self.width + x);
        [0, 1, 2].map(|c| f64::from(self.rgb[i + c]))
    }

    /// The colour at a place between pixels.
    fn at(&self, p: DVec2) -> [f64; 3] {
        let (x, y) = ((p.x - 0.5).clamp(0.0, self.width as f64 - 1.001), (p.y - 0.5).clamp(0.0, self.height as f64 - 1.001));
        let (i, j) = (x as usize, y as usize);
        let (u, v) = (x - i as f64, y - j as f64);
        let c = [self.pixel(i, j), self.pixel(i + 1, j), self.pixel(i, j + 1), self.pixel(i + 1, j + 1)];
        [0, 1, 2].map(|k| (c[0][k] * (1.0 - u) + c[1][k] * u) * (1.0 - v) + (c[2][k] * (1.0 - u) + c[3][k] * u) * v)
    }

    /// Paper is bright in all colours, wood and most tables are not.
    fn white(&self, p: DVec2) -> f64 {
        self.at(p).into_iter().fold(f64::MAX, f64::min)
    }

    fn size(&self) -> DVec2 {
        DVec2::new(self.width as f64, self.height as f64)
    }
}

/// What to look for.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    /// The sheet, mm, the shorter side first.
    pub sheet: [f64; 2],
    /// Its corners in parts of the width and height of the photo, from the
    /// top left. None: they are looked for.
    pub corners: Option<[[f64; 2]; 4]>,
    /// 0 to 100: how little a thing may differ from the paper.
    pub sensitivity: f64,
    /// Room around each thing, mm.
    pub room: f64,
    /// Places on the photo: what lies there is left out.
    pub leave_out: Vec<[f64; 2]>,
}

/// One thing, or several that lie so near that they share an outline.
#[derive(Clone, Debug, PartialEq)]
pub struct Outline {
    /// Counter-clockwise, mm from the lower left corner of the sheet, with
    /// the room around it.
    pub points: Vec<[f64; 2]>,
    /// The same on the photo, in parts of its width and height.
    pub on_photo: Vec<[f64; 2]>,
    /// Length and width of the thing itself, mm.
    pub size: [f64; 2],
    /// It reaches the edge of the sheet: a part of it may be missing.
    pub cut_off: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Traced {
    /// The corners of the sheet on the photo, as in `Ask`.
    pub corners: [[f64; 2]; 4],
    /// Width and height of the sheet as it lies in the photo, mm.
    pub sheet: [f64; 2],
    pub outlines: Vec<Outline>,
    /// Pixels of the photo for a millimetre of the sheet, where it is least.
    pub pixels_per_mm: f64,
}

/// Find the sheet and what lies on it.
pub fn trace(photo: &Photo, ask: &Ask) -> Result<Traced> {
    for (name, v, lo, hi) in [("sensitivity", ask.sensitivity, 0.0, 100.0), ("room", ask.room, 0.0, 10.0)] {
        if !(lo..=hi).contains(&v) {
            return Err(bad(format!("`{name}` is {lo} to {hi}")));
        }
    }
    let size = photo.size();
    let corners = match ask.corners {
        Some(c) => {
            if c.iter().flatten().any(|v| !(-0.5..=1.5).contains(v)) {
                return Err(bad("`corners` are parts of the width and height of the photo, from 0 to 1"));
            }
            let c = in_order(c.map(|p| DVec2::from_array(p) * size)).ok_or_else(|| bad("the four corners do not make a sheet"))?;
            // Placed by hand, they are near the edges and not on them.
            sharpen(photo, &c).map_or(c, |s| s.0)
        }
        None => find_sheet(photo).ok_or_else(|| bad("no sheet of paper was found in the photo: give its corners, or take a photo with all of a white sheet on a darker table"))?,
    };
    let side = |a: usize, b: usize| corners[a].distance(corners[b]);
    let (across, down) = (side(0, 1) + side(3, 2), side(0, 3) + side(1, 2));
    let [short, long] = ask.sheet;
    let sheet = if across > down { [long, short] } else { [short, long] };
    let to_photo = view(DVec2::from_array(sheet), &corners).ok_or_else(|| bad("the four corners do not make a sheet"))?;
    let pixels_per_mm = [side(0, 1) / sheet[0], side(3, 2) / sheet[0], side(0, 3) / sheet[1], side(1, 2) / sheet[1]].into_iter().fold(f64::MAX, f64::min);
    let flat = Flat::new(photo, sheet, &to_photo, ask.room);
    let mut things = flat.things(ask.sensitivity);
    let back = to_photo.inverse();
    for p in &ask.leave_out {
        things.forget(through(&back, DVec2::from_array(*p) * size), ask.room + 3.0);
    }
    let outlines = things
        .outlines(ask.room)
        .into_iter()
        .map(|(points, cut_off)| {
            let on_photo = points.iter().map(|p| (through(&to_photo, *p) / size).to_array()).collect();
            let size = across_and_along(&points).map(|v| (v - 2.0 * ask.room).max(0.0));
            // Up is up from here on.
            let points = points.iter().map(|p| [p.x, sheet[1] - p.y]).collect();
            Outline { points, on_photo, size, cut_off }
        })
        .collect();
    Ok(Traced { corners: corners.map(|c| (c / size).to_array()), sheet, outlines, pixels_per_mm })
}

/// A place seen through a camera.
fn through(m: &DMat3, p: DVec2) -> DVec2 {
    let v = *m * DVec3::new(p.x, p.y, 1.0);
    DVec2::new(v.x / v.z, v.y / v.z)
}

/// How the camera sees a rectangle of this size whose corners, from the top
/// left and clockwise, are at these places.
fn view(size: DVec2, to: &[DVec2; 4]) -> Option<DMat3> {
    // From the unit square: Heckbert's formulas.
    let [a, b, c, d] = *to;
    let s = a - b + c - d;
    let (e, f) = (b - c, d - c);
    let det = e.x * f.y - f.x * e.y;
    if det.abs() < 1e-6 {
        return None;
    }
    let g = (s.x * f.y - f.x * s.y) / det;
    let h = (e.x * s.y - s.x * e.y) / det;
    let m = DMat3::from_cols(DVec3::new(b.x - a.x + g * b.x, b.y - a.y + g * b.y, g), DVec3::new(d.x - a.x + h * d.x, d.y - a.y + h * d.y, h), DVec3::new(a.x, a.y, 1.0));
    let m = m * DMat3::from_diagonal(DVec3::new(1.0 / size.x, 1.0 / size.y, 1.0));
    (m.determinant().abs() > 1e-12).then_some(m)
}

/// Four corners from the top left, clockwise as they are seen; None when one
/// of them lies between the others.
fn in_order(c: [DVec2; 4]) -> Option<[DVec2; 4]> {
    let mid = c.iter().sum::<DVec2>() / 4.0;
    let mut c = c;
    c.sort_by(|a, b| (a.y - mid.y).atan2(a.x - mid.x).total_cmp(&(b.y - mid.y).atan2(b.x - mid.x)));
    let first = (0..4).min_by(|a, b| (c[*a].x + c[*a].y).total_cmp(&(c[*b].x + c[*b].y)))?;
    c.rotate_left(first);
    let turns = (0..4).all(|i| (c[(i + 1) % 4] - c[i]).perp_dot(c[(i + 2) % 4] - c[(i + 1) % 4]) > 100.0);
    turns.then_some(c)
}

/// The corners of a bright sheet on a darker ground, in pixels.
fn find_sheet(photo: &Photo) -> Option<[DVec2; 4]> {
    let step = (photo.width.max(photo.height) as f64 / 480.0).max(1.0);
    let (w, h) = ((photo.width as f64 / step) as usize, (photo.height as f64 / step) as usize);
    let mut small = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            // Four places in each square, so that grain does not count.
            let around = [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)];
            small[y * w + x] = (around.iter().map(|(u, v)| photo.white(DVec2::new((x as f64 + u) * step, (y as f64 + v) * step))).sum::<f64>() / 4.0) as f32;
        }
    }
    blur(&mut small, w, h, 1.0);
    let mut sorted = small.clone();
    sorted.sort_by(f32::total_cmp);
    let share = |p: f64| f64::from(sorted[((sorted.len() - 1) as f64 * p) as usize]);
    let (dark, bright) = (share(0.03), share(0.97));
    if bright - dark < 20.0 {
        return None;
    }
    let mut best: Option<(f64, [DVec2; 4])> = None;
    for part in 2..=9 {
        let level = (dark + (bright - dark) * f64::from(part) / 11.0) as f32;
        let mask: Vec<bool> = small.iter().map(|v| *v > level).collect();
        let Some(sheet) = pieces(&mask, w, h).into_iter().max_by_key(Vec::len) else { continue };
        if sheet.len() < w * h / 12 {
            continue;
        }
        // A bright table reaches the edges of the photo; a sheet does not.
        let edge = sheet.iter().filter(|i| *i % w == 0 || *i % w == w - 1 || **i < w || **i >= w * (h - 1)).count();
        if edge > (w + h) / 12 {
            continue;
        }
        let corners: Vec<DVec2> = sheet.iter().flat_map(|i| {
            let (x, y) = ((i % w) as f64, (i / w) as f64);
            [DVec2::new(x, y), DVec2::new(x + 1.0, y), DVec2::new(x, y + 1.0), DVec2::new(x + 1.0, y + 1.0)]
        }).collect();
        let round = hull(corners);
        let Some(four) = four_sides(&round) else { continue };
        // It is a sheet when four straight lines hold it tightly.
        let full = area(&round).abs() / area(&four).abs();
        if full < 0.93 {
            continue;
        }
        let Some(four) = in_order([four[0], four[1], four[2], four[3]].map(|p| p * step)) else { continue };
        let Some((fine, sharp)) = sharpen(photo, &four) else { continue };
        let worth = full.powi(4) * sharp;
        if best.as_ref().is_none_or(|b| worth > b.0) {
            best = Some((worth, fine));
        }
    }
    best.map(|b| b.1)
}

/// Move the sides of a sheet to where the brightness drops most, and how
/// much it drops there.
fn sharpen(photo: &Photo, c: &[DVec2; 4]) -> Option<([DVec2; 4], f64)> {
    let far = (photo.size().length() * 0.012).max(6.0);
    let mut lines = Vec::new();
    let mut drops = f64::MAX;
    for i in 0..4 {
        let (a, b) = (c[i], c[(i + 1) % 4]);
        let along = (b - a).normalize();
        // Clockwise with Y down: outside is to the left.
        let out = -along.perp();
        let mut found: Vec<(DVec2, f64)> = Vec::new();
        for k in 0..60 {
            let on = a.lerp(b, 0.05 + 0.9 * f64::from(k) / 59.0);
            let steps = (2.0 * far).ceil() as usize;
            let seen: Vec<f64> = (0..=steps).map(|s| {
                let p = on + out * (s as f64 - far);
                [-1.5, -0.5, 0.5, 1.5].iter().map(|t| photo.white(p + along * *t)).sum::<f64>() / 4.0
            }).collect();
            let drop = |s: usize| (seen[s - 2] + seen[s - 1] - seen[s + 1] - seen[s + 2]) / 2.0;
            let Some(s) = (2..seen.len() - 2).max_by(|x, y| drop(*x).total_cmp(&drop(*y))) else { continue };
            // Between the pixels, from the drops on either side.
            let side = |s: usize| if (2..seen.len() - 2).contains(&s) { drop(s) } else { 0.0 };
            let (l, m, r) = (side(s - 1), drop(s), side(s + 1));
            let bend = l - 2.0 * m + r;
            let more = if bend < -1e-9 { (0.5 * (l - r) / bend).clamp(-0.5, 0.5) } else { 0.0 };
            found.push((on + out * (s as f64 + more - far), m));
        }
        let mut some: Vec<f64> = found.iter().map(|f| f.1).collect();
        some.sort_by(f64::total_cmp);
        let usual = *some.get(some.len() / 2)?;
        drops = drops.min(usual);
        let mut points: Vec<DVec2> = found.iter().filter(|f| f.1 > 0.4 * usual).map(|f| f.0).collect();
        let mut line = (a, along);
        for _ in 0..6 {
            line = straight(&points)?;
            let off = |p: &DVec2| (*p - line.0).perp_dot(line.1).abs();
            let mut all: Vec<f64> = points.iter().map(off).collect();
            all.sort_by(f64::total_cmp);
            let most = (2.5 * all[all.len() / 2]).max(0.6);
            let kept: Vec<DVec2> = points.iter().filter(|p| off(p) <= most).copied().collect();
            if kept.len() == points.len() || kept.len() < 12 {
                break;
            }
            points = kept;
        }
        lines.push(line);
    }
    let corner = |i: usize| cross(lines[(i + 3) % 4], lines[i]);
    let fine = in_order([corner(0)?, corner(1)?, corner(2)?, corner(3)?])?;
    let near = fine.iter().all(|p| c.iter().any(|q| p.distance(*q) < 4.0 * far));
    (near && drops > 4.0).then_some((fine, drops))
}

/// The line through points that lie nearly on one: a point and its way.
fn straight(points: &[DVec2]) -> Option<(DVec2, DVec2)> {
    if points.len() < 2 {
        return None;
    }
    let mid = points.iter().sum::<DVec2>() / points.len() as f64;
    let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
    for p in points {
        let d = *p - mid;
        xx += d.x * d.x;
        xy += d.x * d.y;
        yy += d.y * d.y;
    }
    Some((mid, DVec2::from_angle(0.5 * (2.0 * xy).atan2(xx - yy))))
}

/// Where two lines meet.
fn cross(a: (DVec2, DVec2), b: (DVec2, DVec2)) -> Option<DVec2> {
    let det = a.1.perp_dot(b.1);
    (det.abs() > 0.05).then(|| a.0 + a.1 * ((b.0 - a.0).perp_dot(b.1) / det))
}

fn area(p: &[DVec2]) -> f64 {
    (0..p.len()).map(|i| p[i].perp_dot(p[(i + 1) % p.len()])).sum::<f64>() / 2.0
}

fn hull(mut p: Vec<DVec2>) -> Vec<DVec2> {
    p.sort_by(|a, b| (a.x, a.y).partial_cmp(&(b.x, b.y)).unwrap_or(std::cmp::Ordering::Equal));
    p.dedup();
    let half = |points: &mut dyn Iterator<Item = &DVec2>| {
        let mut out: Vec<DVec2> = Vec::new();
        for q in points {
            while out.len() > 1 && (out[out.len() - 1] - out[out.len() - 2]).perp_dot(*q - out[out.len() - 1]) <= 0.0 {
                out.pop();
            }
            out.push(*q);
        }
        out.pop();
        out
    };
    let mut all = half(&mut p.iter());
    all.extend(half(&mut p.iter().rev()));
    all
}

/// The four lines that hold a round outline most tightly: sides are left out
/// one by one, always the one that adds least when its neighbours meet.
fn four_sides(round: &[DVec2]) -> Option<Vec<DVec2>> {
    let mut p = round.to_vec();
    while p.len() > 4 {
        let n = p.len();
        let mut best: Option<(f64, usize, DVec2)> = None;
        for i in 0..n {
            let (a, b, c, d) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n], p[(i + 2) % n]);
            let (u, v) = (b - a, c - d);
            let det = u.perp_dot(v);
            if det.abs() < 1e-9 {
                continue;
            }
            let t = (d - a).perp_dot(v) / det;
            let s = (d - a).perp_dot(u) / det;
            // They must meet beyond the side that goes.
            if t < 1.0 - 1e-9 || s < 1.0 - 1e-9 {
                continue;
            }
            let meet = a + u * t;
            let more = ((b - meet).perp_dot(c - meet) / 2.0).abs();
            if best.is_none_or(|x| more < x.0) {
                best = Some((more, i, meet));
            }
        }
        let (_, i, meet) = best?;
        p[i] = meet;
        p.remove((i + 1) % n);
    }
    (p.len() == 4).then_some(p)
}

/// Places that are on and touch each other, as lists of their numbers.
fn pieces(mask: &[bool], w: usize, h: usize) -> Vec<Vec<usize>> {
    let mut seen = vec![false; mask.len()];
    let mut out = Vec::new();
    for start in 0..mask.len() {
        if !mask[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        let mut all = vec![start];
        let mut at = 0;
        while at < all.len() {
            let i = all[at];
            at += 1;
            let (x, y) = (i % w, i / w);
            for (ok, j) in [(x > 0, i.wrapping_sub(1)), (x + 1 < w, i + 1), (y > 0, i.wrapping_sub(w)), (y + 1 < h, i + w)] {
                if ok && mask[j] && !seen[j] {
                    seen[j] = true;
                    all.push(j);
                }
            }
        }
        out.push(all);
    }
    out
}

/// Soften a picture.
fn blur(v: &mut [f32], w: usize, h: usize, sigma: f64) {
    let r = (3.0 * sigma).ceil() as i64;
    let mut k: Vec<f32> = (-r..=r).map(|i| (-0.5 * (i as f64 / sigma).powi(2)).exp() as f32).collect();
    let sum: f32 = k.iter().sum();
    k.iter_mut().for_each(|x| *x /= sum);
    let mut line = Vec::new();
    let mut pass = |v: &mut [f32], n: usize, lines: usize, step: usize, next: usize| {
        for l in 0..lines {
            line.clear();
            line.extend((0..n).map(|i| v[l * next + i * step]));
            for i in 0..n {
                v[l * next + i * step] = k.iter().enumerate().map(|(j, k)| k * line[(i as i64 + j as i64 - r).clamp(0, n as i64 - 1) as usize]).sum();
            }
        }
    };
    pass(v, w, h, 1, w);
    pass(v, h, w, w, 1);
}

/// How far each place is from the nearest one that is on, in places; very
/// far when none is.
fn distance(on: impl Fn(usize) -> bool, w: usize, h: usize) -> Vec<f32> {
    const FAR: f64 = 1e12;
    let mut d: Vec<f64> = (0..w * h).map(|i| if on(i) { 0.0 } else { FAR }).collect();
    let n = w.max(h);
    let (mut f, mut v, mut z) = (vec![0.0; n], vec![0usize; n], vec![0.0; n + 1]);
    // Felzenszwalb and Huttenlocher: the lowest of many parabolas, first
    // down the columns and then along the rows.
    let mut pass = |d: &mut [f64], n: usize, lines: usize, step: usize, next: usize| {
        for l in 0..lines {
            for i in 0..n {
                f[i] = d[l * next + i * step];
            }
            let mut k = 0;
            (v[0], z[0], z[1]) = (0, f64::NEG_INFINITY, f64::INFINITY);
            for q in 1..n {
                let meet = |p: usize| ((f[q] + (q * q) as f64) - (f[p] + (p * p) as f64)) / (2.0 * (q as f64 - p as f64));
                let mut s = meet(v[k]);
                while s <= z[k] {
                    k -= 1;
                    s = meet(v[k]);
                }
                k += 1;
                (v[k], z[k], z[k + 1]) = (q, s, f64::INFINITY);
            }
            k = 0;
            for i in 0..n {
                while z[k + 1] < i as f64 {
                    k += 1;
                }
                let off = i as f64 - v[k] as f64;
                d[l * next + i * step] = off * off + f[v[k]];
            }
        }
    };
    pass(&mut d, h, w, w, 1);
    pass(&mut d, w, h, 1, w);
    d.into_iter().map(|v| v.sqrt() as f32).collect()
}

/// The sheet as if seen from straight above: how much each place differs
/// from bare paper. There is a border around it for the room of outlines.
struct Flat {
    w: usize,
    h: usize,
    border: usize,
    differs: Vec<f32>,
}

impl Flat {
    fn new(photo: &Photo, sheet: [f64; 2], to_photo: &DMat3, room: f64) -> Flat {
        let (cols, rows) = ((sheet[0] * FINE) as usize, (sheet[1] * FINE) as usize);
        let at = |x: usize, y: usize| photo.at(through(to_photo, DVec2::new(x as f64 + 0.5, y as f64 + 0.5) / FINE));
        let seen: Vec<[f32; 3]> = (0..rows).flat_map(|y| (0..cols).map(move |x| (x, y))).map(|(x, y)| at(x, y).map(|v| v as f32)).collect();
        let paper = Paper::of(&seen, cols, rows);
        let border = ((room + 3.0) * FINE).ceil() as usize;
        let (w, h) = (cols + 2 * border, rows + 2 * border);
        let mut differs = vec![0.0f32; w * h];
        for y in 0..rows {
            for x in 0..cols {
                let (bare, now) = (paper.at(x, y), seen[y * cols + x]);
                let part = [0, 1, 2].map(|c| f64::from(now[c]) / bare[c]);
                let light = part.iter().sum::<f64>() / 3.0;
                let tint = part.iter().copied().fold(0.0, f64::max) - part.iter().copied().fold(f64::MAX, f64::min);
                // A shadow has no colour of its own: colour counts for more.
                differs[(y + border) * w + x + border] = (1.0 - light).abs().max(1.5 * tint) as f32;
            }
        }
        blur(&mut differs, w, h, 1.0);
        Flat { w, h, border, differs }
    }

    /// Places where brightness or colour change most, by more than this from
    /// one to the next.
    fn edges(&self, least: f32) -> Vec<usize> {
        let (w, v) = (self.w, &self.differs);
        let slope = |i: usize| ((v[i + 1] - v[i - 1]) / 2.0, (v[i + w] - v[i - w]) / 2.0);
        let steep = |i: usize| {
            let (x, y) = slope(i);
            x.hypot(y)
        };
        (2 * w..v.len() - 2 * w)
            .filter(|i| {
                let here = steep(*i);
                if here < least {
                    return false;
                }
                // Only the ridge: the line itself, not what is beside it.
                let (x, y) = slope(*i);
                let next = (x / here).round() as i64 + (y / here).round() as i64 * w as i64;
                let side = |k: i64| steep((*i as i64 + k) as usize);
                here >= side(next) && here > side(-next)
            })
            .collect()
    }

    /// Sharp edges with the weak stretches between them: a glint as bright as
    /// the paper breaks the edge of a thing into bits. Only `new` places count:
    /// the edge of a shadow is not sharp because it begins at a sharp one.
    fn lines(&self, least: f32, new: impl Fn(&usize) -> bool) -> Vec<usize> {
        let (w, h) = (self.w, self.h);
        let mark = |least: f32| {
            let mut m = vec![false; w * h];
            self.edges(least).into_iter().filter(&new).for_each(|i| m[i] = true);
            m
        };
        let (weak, sharp) = (mark(least * WEAK), mark(least));
        // What touches by a corner only is one line, too.
        let near = distance(|i| weak[i], w, h);
        let wide: Vec<bool> = near.iter().map(|d| *d < 1.5).collect();
        let mut out = Vec::new();
        for line in pieces(&wide, w, h) {
            let (all, good) = line.iter().fold((0, 0), |n, i| (n.0 + usize::from(weak[*i]), n.1 + usize::from(sharp[*i])));
            let keep = if good * 4 >= all { &weak } else { &sharp };
            out.extend(line.into_iter().filter(|i| keep[*i]));
        }
        out
    }

    fn inside(&self, i: usize, edge: f64) -> bool {
        let b = self.border + (edge * FINE) as usize;
        let (x, y) = (i % self.w, i / self.w);
        x >= b && x < self.w - b && y >= b && y < self.h - b
    }

    /// Where the things are that lie on the sheet.
    fn things(&self, sensitivity: f64) -> Things {
        let (w, h) = (self.w, self.h);
        let level = (LEAST * 2f64.powf((50.0 - sensitivity) / 20.0)) as f32;
        let mut mask: Vec<bool> = (0..w * h).map(|i| self.differs[i] > level && self.inside(i, EDGE)).collect();
        // The shadow beside a dark thing differs more than a light thing
        // does: each is told from the paper by its own measure.
        for piece in pieces(&mask, w, h) {
            let mut all: Vec<f32> = piece.iter().map(|i| self.differs[*i]).collect();
            let half = all.len() / 2;
            let usual = *all.select_nth_unstable_by(half, f32::total_cmp).1;
            let own = (0.4 * usual).clamp(level, level.max(0.35));
            piece.into_iter().filter(|i| self.differs[*i] < own).for_each(|i| mask[i] = false);
        }
        // Bright metal is hardly darker than paper, but its edges are sharp,
        // as those of a shadow are not: what they go round is filled below.
        let out = distance(|i| mask[i], w, h);
        let new = |i: &usize| f64::from(out[*i]) > 0.5 * FINE && self.inside(*i, EDGE + 1.0);
        self.lines(SHARP * level / LEAST as f32, new).into_iter().for_each(|i| mask[i] = true);
        // Glints are closed, and holes: a pocket has none.
        grow(&mut mask, w, h, 1.0);
        let open = pieces(&mask.iter().map(|m| !m).collect::<Vec<_>>(), w, h);
        for hole in open.into_iter().filter(|p| !p.contains(&0)) {
            hole.into_iter().for_each(|i| mask[i] = true);
        }
        shrink(&mut mask, w, h, 0.6);
        let deep = distance(|i| !mask[i], w, h);
        let mut all: Vec<(Vec<usize>, bool)> = Vec::new();
        for piece in pieces(&mask, w, h) {
            let cut_off = piece.iter().any(|i| !self.inside(*i, EDGE + 0.5));
            let thick = piece.iter().map(|i| deep[*i]).fold(0.0, f32::max) * 2.0 / FINE as f32;
            // The shadow along the edge of a sheet that does not lie flat.
            let edge = cut_off && thick < 4.0;
            if piece.len() as f64 >= SMALL * FINE * FINE && !edge {
                all.push((piece, cut_off));
            }
        }
        Things { w, h, border: self.border, all }
    }
}

/// Add what is nearer than `r` mm on all sides: gaps and glints close, the
/// outside stays where it was.
fn grow(mask: &mut [bool], w: usize, h: usize, r: f64) {
    let r = (r * FINE) as f32;
    let out = distance(|i| mask[i], w, h);
    let wide: Vec<bool> = out.iter().map(|d| *d <= r).collect();
    let deep = distance(|i| !wide[i], w, h);
    mask.iter_mut().zip(deep).for_each(|(m, d)| *m |= d > r);
}

/// Take away what is thinner than twice `r` mm.
fn shrink(mask: &mut [bool], w: usize, h: usize, r: f64) {
    let r = (r * FINE) as f32;
    let deep = distance(|i| !mask[i], w, h);
    let core: Vec<bool> = deep.iter().map(|d| *d > r).collect();
    let out = distance(|i| core[i], w, h);
    mask.iter_mut().zip(out).for_each(|(m, d)| *m &= d <= r);
}

/// How bright bare paper is all over the sheet: for each colour a smooth
/// surface of the second degree.
struct Paper {
    w: f64,
    h: f64,
    of: [[f64; 6]; 3],
}

impl Paper {
    fn terms(x: f64, y: f64) -> [f64; 6] {
        [1.0, x, y, x * x, x * y, y * y]
    }

    fn at(&self, x: usize, y: usize) -> [f64; 3] {
        let t = Self::terms(x as f64 / self.w, y as f64 / self.h);
        self.of.map(|k| k.iter().zip(t).map(|(k, t)| k * t).sum::<f64>().max(8.0))
    }

    fn of(seen: &[[f32; 3]], w: usize, h: usize) -> Paper {
        // Squares of 6 mm, each as bright as its brighter places.
        let step = (6.0 * FINE) as usize;
        let mut blocks: Vec<([f64; 6], [f64; 3], f64)> = Vec::new();
        for by in 0..h / step {
            for bx in 0..w / step {
                let mut all: Vec<[f32; 3]> = (0..step).step_by(2).flat_map(|y| (0..step).step_by(2).map(move |x| (x, y))).map(|(x, y)| seen[(by * step + y) * w + bx * step + x]).collect();
                all.sort_by(|a, b| a.iter().sum::<f32>().total_cmp(&b.iter().sum::<f32>()));
                let c = all[all.len() * 2 / 3].map(f64::from);
                let t = Self::terms((bx as f64 + 0.5) * step as f64 / w as f64, (by as f64 + 0.5) * step as f64 / h as f64);
                blocks.push((t, c, c.iter().sum::<f64>() / 3.0));
            }
        }
        let mut light: Vec<f64> = blocks.iter().map(|b| b.2).collect();
        light.sort_by(f64::total_cmp);
        let bright = light[(light.len() - 1) * 9 / 10];
        let mut bare: Vec<bool> = blocks.iter().map(|b| b.2 > 0.6 * bright).collect();
        for most in [0.2, 0.12, 0.08, 0.05, 0.04, 0.04] {
            let Some(k) = fit(blocks.iter().zip(&bare).filter(|b| *b.1).map(|(b, _)| (b.0, b.2))) else { break };
            for (b, on) in blocks.iter().zip(&mut bare) {
                let should: f64 = k.iter().zip(b.0).map(|(k, t)| k * t).sum();
                *on = b.2 > (1.0 - most) * should && b.2 < (1.0 + 2.0 * most) * should;
            }
        }
        let flat = |c: usize| {
            let mut all: Vec<f64> = blocks.iter().map(|b| b.1[c]).collect();
            all.sort_by(f64::total_cmp);
            [all[(all.len() - 1) * 9 / 10], 0.0, 0.0, 0.0, 0.0, 0.0]
        };
        let of = [0, 1, 2].map(|c| fit(blocks.iter().zip(&bare).filter(|b| *b.1).map(|(b, _)| (b.0, b.1[c]))).unwrap_or_else(|| flat(c)));
        Paper { w: w as f64, h: h as f64, of }
    }
}

/// The six numbers that suit the values best; None for too few of them.
fn fit(points: impl Iterator<Item = ([f64; 6], f64)>) -> Option<[f64; 6]> {
    let mut m = [[0.0f64; 7]; 6];
    let mut n = 0;
    for (t, v) in points {
        n += 1;
        for i in 0..6 {
            for j in 0..6 {
                m[i][j] += t[i] * t[j];
            }
            m[i][6] += t[i] * v;
        }
    }
    if n < 40 {
        return None;
    }
    for i in 0..6 {
        let top = (i..6).max_by(|a, b| m[*a][i].abs().total_cmp(&m[*b][i].abs()))?;
        m.swap(i, top);
        if m[i][i].abs() < 1e-9 * f64::from(n) {
            return None;
        }
        for r in 0..6 {
            if r != i {
                let by = m[r][i] / m[i][i];
                let row = m[i];
                m[r].iter_mut().zip(row).for_each(|(a, b)| *a -= by * b);
            }
        }
    }
    Some([0, 1, 2, 3, 4, 5].map(|i| m[i][6] / m[i][i]))
}

/// The things on the sheet: the places each one covers, and whether it is
/// cut off by the edge.
struct Things {
    w: usize,
    h: usize,
    border: usize,
    all: Vec<(Vec<usize>, bool)>,
}

impl Things {
    /// Leave out what lies at a place on the sheet, or this near to it, mm.
    fn forget(&mut self, at: DVec2, most: f64) {
        let (w, border) = (self.w, self.border as f64);
        let off = |piece: &[usize]| {
            piece.iter().map(|i| (DVec2::new((i % w) as f64, (i / w) as f64) + 0.5 - border).distance(at * FINE)).fold(f64::MAX, f64::min) / FINE
        };
        let near = self.all.iter().map(|p| off(&p.0)).enumerate().min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((i, _)) = near.filter(|n| n.1 < most) {
            self.all.remove(i);
        }
    }

    /// Smooth outlines at this distance, mm from the top left corner of the
    /// sheet and counter-clockwise as they are seen, and whether one is cut off.
    fn outlines(&self, room: f64) -> Vec<(Vec<DVec2>, bool)> {
        let (w, h) = (self.w, self.h);
        let mut mask = vec![false; w * h];
        self.all.iter().flat_map(|p| &p.0).for_each(|i| mask[*i] = true);
        if self.all.is_empty() {
            return Vec::new();
        }
        let (out, deep) = (distance(|i| mask[i], w, h), distance(|i| !mask[i], w, h));
        let mut away: Vec<f32> = (0..w * h).map(|i| if mask[i] { 0.5 - deep[i] } else { out[i] - 0.5 }).collect();
        blur(&mut away, w, h, 1.5);
        let level = (room * FINE) as f32;
        let mut made: Vec<(Vec<DVec2>, bool)> = rings(&away, w, h, level)
            .into_iter()
            // The others are holes.
            .filter(|r| area(r) < -SMALL * FINE * FINE * 0.5)
            .map(|r| {
                let cut = self.all.iter().filter(|p| p.1).any(|p| {
                    let first = DVec2::new((p.0[0] % w) as f64 + 0.5, (p.0[0] / w) as f64 + 0.5);
                    holds(&r, first)
                });
                (thinned(&smooth(&r.iter().map(|p| (*p - self.border as f64) / FINE).collect::<Vec<_>>()), 0.04), cut)
            })
            .collect();
        let middle = |p: &[DVec2]| p.iter().fold((DVec2::MAX, DVec2::MIN), |a, p| (a.0.min(*p), a.1.max(*p)));
        made.sort_by(|a, b| {
            let (a, b) = (middle(&a.0), middle(&b.0));
            (a.0.x + a.1.x).total_cmp(&(b.0.x + b.1.x))
        });
        made
    }
}

/// Whether a closed line goes around a place.
pub(crate) fn holds(ring: &[DVec2], p: DVec2) -> bool {
    let mut inside = false;
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
            inside = !inside;
        }
    }
    inside
}

/// The closed lines where a field of numbers has one value: marching
/// squares. What is below the value is kept on one side.
fn rings(v: &[f32], w: usize, h: usize, level: f32) -> Vec<Vec<DVec2>> {
    use std::collections::HashMap;
    // Each crossed side of a square leads to the next: sides are numbered
    // by the place they begin at, across or down.
    let mut next: HashMap<usize, usize> = HashMap::new();
    let low = |x: usize, y: usize| v[y * w + x] < level;
    for y in 0..h - 1 {
        for x in 0..w - 1 {
            let i = y * w + x;
            let (top, right, bottom, left) = (2 * i, 2 * (i + 1) + 1, 2 * (i + w), 2 * i + 1);
            let key = u8::from(low(x, y)) | u8::from(low(x + 1, y)) << 1 | u8::from(low(x + 1, y + 1)) << 2 | u8::from(low(x, y + 1)) << 3;
            let middle = (v[i] + v[i + 1] + v[i + w] + v[i + w + 1]) / 4.0 < level;
            // Counter-clockwise as seen: what is low is to the left.
            let ways: &[(usize, usize)] = match key {
                1 => &[(left, top)],
                2 => &[(top, right)],
                3 => &[(left, right)],
                4 => &[(right, bottom)],
                5 if middle => &[(left, bottom), (right, top)],
                5 => &[(left, top), (right, bottom)],
                6 => &[(top, bottom)],
                7 => &[(left, bottom)],
                8 => &[(bottom, left)],
                9 => &[(bottom, top)],
                10 if middle => &[(top, left), (bottom, right)],
                10 => &[(top, right), (bottom, left)],
                11 => &[(bottom, right)],
                12 => &[(right, left)],
                13 => &[(right, top)],
                14 => &[(top, left)],
                _ => &[],
            };
            next.extend(ways.iter().copied());
        }
    }
    let place = |side: usize| {
        let i = side / 2;
        let j = if side.is_multiple_of(2) { i + 1 } else { i + w };
        let (a, b) = (v[i], v[j]);
        let t = f64::from(if (b - a).abs() > 1e-9 { ((level - a) / (b - a)).clamp(0.0, 1.0) } else { 0.5 });
        let (x, y) = ((i % w) as f64 + 0.5, (i / w) as f64 + 0.5);
        if side.is_multiple_of(2) { DVec2::new(x + t, y) } else { DVec2::new(x, y + t) }
    };
    let mut starts: Vec<usize> = next.keys().copied().collect();
    starts.sort_unstable();
    let mut out = Vec::new();
    for start in starts {
        let mut ring = Vec::new();
        let mut at = start;
        while let Some(to) = next.remove(&at) {
            ring.push(place(at));
            at = to;
        }
        if at == start && ring.len() > 3 {
            out.push(ring);
        }
    }
    out
}

/// A closed line without the stairs that a gentle slope makes on a grid: the
/// mean of what is near along the line, taken twice so that bends keep their
/// size. No point moves farther than a stair is high.
fn smooth(ring: &[DVec2]) -> Vec<DVec2> {
    const NEAR: f64 = 2.25;
    const STAIR: f64 = 0.6 / FINE;
    let n = ring.len();
    let steps: Vec<f64> = (0..n).map(|i| ring[i].distance(ring[(i + 1) % n])).collect();
    let mean = |line: &[DVec2]| -> Vec<DVec2> {
        (0..n)
            .map(|i| {
                let (mut sum, mut all) = (line[i] * steps[i], steps[i]);
                for ahead in [true, false] {
                    let (mut j, mut far) = (i, 0.0);
                    for _ in 0..n / 2 {
                        let to = if ahead { (j + 1) % n } else { (j + n - 1) % n };
                        far += steps[if ahead { j } else { to }];
                        if far > 3.0 * NEAR {
                            break;
                        }
                        j = to;
                        let weight = steps[j] * (-0.5 * (far / NEAR).powi(2)).exp();
                        sum += line[j] * weight;
                        all += weight;
                    }
                }
                if all > 0.0 { sum / all } else { line[i] }
            })
            .collect()
    };
    let once = mean(ring);
    let twice = mean(&once);
    (0..n).map(|i| ring[i] + (2.0 * once[i] - twice[i] - ring[i]).clamp_length_max(STAIR)).collect()
}

/// A closed line with fewer points, nowhere farther off than `most`.
fn thinned(ring: &[DVec2], most: f64) -> Vec<DVec2> {
    let far = (0..ring.len()).max_by(|a, b| ring[*a].distance(ring[0]).total_cmp(&ring[*b].distance(ring[0]))).unwrap_or(0);
    let mut keep = vec![false; ring.len() + 1];
    (keep[0], keep[far], keep[ring.len()]) = (true, true, true);
    let mut wait = vec![(0, far), (far, ring.len())];
    while let Some((a, b)) = wait.pop() {
        let (p, q) = (ring[a], ring[b % ring.len()]);
        let way = (q - p).normalize_or_zero();
        let off = |i: usize| (ring[i] - p).perp_dot(way).abs();
        if let Some(m) = (a + 1..b).max_by(|x, y| off(*x).total_cmp(&off(*y))).filter(|m| off(*m) > most) {
            keep[m] = true;
            wait.extend([(a, m), (m, b)]);
        }
    }
    ring.iter().zip(keep).filter(|p| p.1).map(|p| *p.0).collect()
}

/// Length and width of the smallest upright or turned box around points.
fn across_and_along(points: &[DVec2]) -> [f64; 2] {
    let round = hull(points.to_vec());
    let mut best = [f64::MAX, 1.0];
    for i in 0..round.len() {
        let way = (round[(i + 1) % round.len()] - round[i]).normalize_or(DVec2::X);
        let reach = |w: DVec2| {
            let (lo, hi) = round.iter().map(|p| p.dot(w)).fold((f64::MAX, f64::MIN), |a, v| (a.0.min(v), a.1.max(v)));
            hi - lo
        };
        let (a, b) = (reach(way), reach(way.perp()));
        if a * b < best[0] * best[1] {
            best = [a.max(b), a.min(b)];
        }
    }
    best
}
