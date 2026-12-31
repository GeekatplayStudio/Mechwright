//! Pictures of the model without a window or a graphics card: a small
//! software renderer and a PNG writer, so that a script or an assistant
//! can look at what it has built.

use std::io::Write as _;

use glam::DVec3;

use crate::mesh::TriMesh;

/// Where the picture is taken from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Turn around the vertical axis, degrees. 0 looks from +X, 90 from +Y.
    pub azimuth_deg: f64,
    /// Height of the eye above the plate, degrees. 90 looks straight down.
    pub elevation_deg: f64,
    pub width: u32,
    pub height: u32,
    /// 1 fits the model in the picture; 2 is twice as close.
    pub zoom: f64,
}

impl Default for View {
    fn default() -> Self {
        View { azimuth_deg: -60.0, elevation_deg: 30.0, width: 640, height: 480, zoom: 1.0 }
    }
}

impl View {
    /// One of the named views, or `None` if the name is not one.
    pub fn named(name: &str) -> Option<(f64, f64)> {
        Some(match name {
            "iso" => (-60.0, 30.0),
            "front" => (-90.0, 0.0),
            "back" => (90.0, 0.0),
            "right" => (0.0, 0.0),
            "left" => (180.0, 0.0),
            "top" => (-90.0, 90.0),
            "bottom" => (-90.0, -90.0),
            _ => return None,
        })
    }
}

const BACKGROUND: [u8; 3] = [34, 36, 41];

/// How the model lies in the picture: twice its size, for smooth edges.
struct Fit {
    right: DVec3,
    up: DVec3,
    to_eye: DVec3,
    middle: [f64; 2],
    scale: f64,
    size: [f64; 2],
}

impl Fit {
    /// `None` when there is nothing to see.
    fn new(parts: &[(TriMesh, [u8; 3])], view: &View) -> Option<Fit> {
        let size = [view.width, view.height].map(|v| f64::from(v.clamp(16, 2048) * 2));
        let (az, el) = (view.azimuth_deg.to_radians(), view.elevation_deg.clamp(-90.0, 90.0).to_radians());
        let to_eye = DVec3::new(el.cos() * az.cos(), el.cos() * az.sin(), el.sin());
        let mut right = DVec3::Z.cross(to_eye);
        if right.length() < 1e-6 {
            // Looking straight down or up: keep the named top view's X to the right.
            right = DVec3::new(-az.sin(), az.cos(), 0.0);
        }
        let right = right.normalize();
        let up = to_eye.cross(right).normalize();
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for (mesh, _) in parts {
            for p in &mesh.positions {
                let p = DVec3::from_array(*p);
                let s = [p.dot(right), p.dot(up)];
                for k in 0..2 {
                    lo[k] = lo[k].min(s[k]);
                    hi[k] = hi[k].max(s[k]);
                }
            }
        }
        let span = [(hi[0] - lo[0]).max(1e-6), (hi[1] - lo[1]).max(1e-6)];
        let scale = (size[0] * 0.9 / span[0]).min(size[1] * 0.9 / span[1]) * view.zoom.clamp(0.05, 50.0);
        lo[0].is_finite().then(|| Fit { right, up, to_eye, middle: [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0], scale, size })
    }

    fn screen(&self, p: DVec3) -> [f64; 3] {
        [
            self.size[0] / 2.0 + (p.dot(self.right) - self.middle[0]) * self.scale,
            self.size[1] / 2.0 - (p.dot(self.up) - self.middle[1]) * self.scale,
            p.dot(self.to_eye),
        ]
    }
}

/// Draw the meshes, each in its colour, as `width * height * 3` bytes of
/// RGB, top row first. Parallel projection, so sizes can be compared.
pub fn render(parts: &[(TriMesh, [u8; 3])], view: &View) -> Vec<u8> {
    render_marked(parts, view, BACKGROUND).0
}

/// The same on another background, such as white for paper, and for every
/// mesh a point in the picture where it can be seen, near the middle of what
/// is seen of it. `None` for a mesh that is hidden.
pub fn render_marked(parts: &[(TriMesh, [u8; 3])], view: &View, background: [u8; 3]) -> (Vec<u8>, Vec<Option<[u32; 2]>>) {
    let w = view.width.clamp(16, 2048) as usize;
    let h = view.height.clamp(16, 2048) as usize;
    // Drawn at twice the size and averaged down, for smooth edges.
    let (sw, sh) = (w * 2, h * 2);
    let mut colour = vec![background; sw * sh];
    let mut owner = vec![usize::MAX; sw * sh];
    if let Some(fit) = Fit::new(parts, view) {
        let to_eye = fit.to_eye;
        let light = (to_eye * 0.55 + fit.up * 0.6 + fit.right * 0.35).normalize();
        let screen = |p: DVec3| fit.screen(p);
        let mut depth = vec![f64::NEG_INFINITY; sw * sh];
        for (part, (mesh, rgb)) in parts.iter().enumerate() {
            for t in &mesh.tris {
                let get = |i: u32| mesh.positions.get(i as usize).map(|p| DVec3::from_array(*p));
                let (Some(a), Some(b), Some(c)) = (get(t[0]), get(t[1]), get(t[2])) else { continue };
                let normal = (b - a).cross(c - a).normalize_or_zero();
                // Faces turned away are the inside of a cut: drawn dark.
                let facing = normal.dot(to_eye);
                let shade = if facing >= 0.0 { 0.32 + 0.68 * normal.dot(light).max(0.0) } else { 0.22 };
                let paint = rgb.map(|v| (f64::from(v) * shade).round().clamp(0.0, 255.0) as u8);
                let (pa, pb, pc) = (screen(a), screen(b), screen(c));
                let area = (pb[0] - pa[0]) * (pc[1] - pa[1]) - (pc[0] - pa[0]) * (pb[1] - pa[1]);
                if area.abs() < 1e-12 {
                    continue;
                }
                let x0 = pa[0].min(pb[0]).min(pc[0]).floor().max(0.0) as usize;
                let x1 = (pa[0].max(pb[0]).max(pc[0]).ceil().max(0.0) as usize).min(sw.saturating_sub(1));
                let y0 = pa[1].min(pb[1]).min(pc[1]).floor().max(0.0) as usize;
                let y1 = (pa[1].max(pb[1]).max(pc[1]).ceil().max(0.0) as usize).min(sh.saturating_sub(1));
                for y in y0..=y1 {
                    for x in x0..=x1 {
                        let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
                        // Weights of the three corners at this pixel.
                        let wa = ((pb[0] - px) * (pc[1] - py) - (pc[0] - px) * (pb[1] - py)) / area;
                        let wb = ((pc[0] - px) * (pa[1] - py) - (pa[0] - px) * (pc[1] - py)) / area;
                        let wc = 1.0 - wa - wb;
                        if wa < 0.0 || wb < 0.0 || wc < 0.0 {
                            continue;
                        }
                        let z = wa * pa[2] + wb * pb[2] + wc * pc[2];
                        let i = y * sw + x;
                        if z > depth[i] {
                            depth[i] = z;
                            colour[i] = paint;
                            owner[i] = part;
                        }
                    }
                }
            }
        }
    }
    let mut out = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            for k in 0..3 {
                let sum: u32 = [(0, 0), (1, 0), (0, 1), (1, 1)].iter().map(|(dx, dy)| u32::from(colour[(y * 2 + dy) * sw + x * 2 + dx][k])).sum();
                out.push((sum / 4) as u8);
            }
        }
    }
    (out, seen(&owner, sw, parts.len()))
}

/// For each part the pixel of its own that is nearest to the middle of them.
fn seen(owner: &[usize], width: usize, parts: usize) -> Vec<Option<[u32; 2]>> {
    let mut sums = vec![[0.0; 3]; parts];
    let mine = || owner.iter().enumerate().filter(|(_, o)| **o < parts).map(|(i, o)| (*o, [(i % width) as f64, (i / width) as f64]));
    for (o, at) in mine() {
        sums[o] = [sums[o][0] + at[0], sums[o][1] + at[1], sums[o][2] + 1.0];
    }
    let mut best = vec![(f64::INFINITY, [0; 2]); parts];
    for (o, at) in mine() {
        let [x, y, n] = sums[o];
        let away = (at[0] - x / n).hypot(at[1] - y / n);
        if away < best[o].0 {
            best[o] = (away, [at[0] as u32 / 2, at[1] as u32 / 2]);
        }
    }
    // A few pixels in a corner are not worth a number.
    best.iter().zip(&sums).map(|(b, s)| (s[2] >= 40.0).then_some(b.1)).collect()
}

pub(crate) fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for b in bytes {
        crc ^= u32::from(*b);
        for _ in 0..8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let mut body = kind.to_vec();
    body.extend_from_slice(data);
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc32(&body).to_be_bytes());
}

/// A PNG file from RGB bytes. Any reader opens it.
pub fn png(rgb: &[u8], width: u32, height: u32) -> Vec<u8> {
    written(rgb, width, height, 3)
}

/// The same from bytes of RGBA, for a picture that lies on something else.
pub fn png_with_alpha(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    written(rgba, width, height, 4)
}

fn written(pixels: &[u8], width: u32, height: u32, channels: usize) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    // Each row starts with a byte saying how it is filtered: 0, not at all.
    let mut raw = Vec::with_capacity((w * channels + 1) * h);
    for row in pixels.chunks(w * channels).take(h) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut packer = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    // Writing into memory cannot fail.
    let _ = packer.write_all(&raw);
    let z = packer.finish().unwrap_or_default();

    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut header = Vec::new();
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    // 8 bits a channel, RGB or RGBA, the standard compression and filtering, not interlaced.
    header.extend_from_slice(&[8, if channels == 4 { 6 } else { 2 }, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// Standard base64, for sending a picture inside a JSON answer.
pub fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for group in bytes.chunks(3) {
        let n = (u32::from(group[0]) << 16) | (u32::from(*group.get(1).unwrap_or(&0)) << 8) | u32::from(*group.get(2).unwrap_or(&0));
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if group.len() > 1 { ALPHABET[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if group.len() > 2 { ALPHABET[n as usize & 63] as char } else { '=' });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_triangle_shows_up_and_the_png_is_well_formed() {
        let mesh = TriMesh { positions: vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0]], tris: vec![[0, 1, 2]] };
        let view = View { azimuth_deg: -90.0, elevation_deg: 90.0, width: 64, height: 48, zoom: 1.0 };
        let rgb = render(&[(mesh, [200, 100, 50])], &view);
        assert_eq!(rgb.len(), 64 * 48 * 3);
        assert!(rgb.chunks(3).any(|p| p[0] > 100), "the part is drawn");
        assert_eq!(&rgb[0..3], &BACKGROUND, "the corner is background");
        let file = png(&rgb, 64, 48);
        assert_eq!(&file[1..4], b"PNG");
        assert_eq!(&file[file.len() - 8..file.len() - 4], b"IEND");
        assert_eq!(crc32(b"IEND"), 0xAE42_6082);
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
    }
}
