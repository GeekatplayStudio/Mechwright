//! Pictures from elsewhere, read small: to show what something looks like.

use std::io::Cursor;

use image::imageops::FilterType;
use image::{DynamicImage, ImageReader, Limits};

/// The largest picture that is read at all, pixels along a side.
const MOST: u32 = 8000;
/// And how much memory reading it may take.
const MEMORY: u64 = 256 * 1024 * 1024;

/// RGBA, row by row.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

/// Read a JPEG, PNG or WebP and make it small enough for a place. None for
/// anything else: what comes from elsewhere is not trusted.
pub fn small(bytes: &[u8], width: u32, height: u32) -> Option<Picture> {
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = Limits::default();
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(MOST), Some(MOST), Some(MEMORY));
    reader.limits(limits);
    let picture = reader.decode().ok()?;
    let fits = picture.width() <= width && picture.height() <= height;
    let picture = if fits { picture } else { DynamicImage::resize(&picture, width, height, FilterType::Triangle) };
    let rgba = picture.to_rgba8();
    Some(Picture { width: rgba.width() as usize, height: rgba.height() as usize, rgba: rgba.into_raw() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshot::{png, png_with_alpha};

    #[test]
    fn a_picture_is_made_small_and_keeps_its_form() {
        let large = png(&[200; 900 * 300 * 3], 900, 300);
        let p = small(&large, 300, 300).unwrap();
        assert_eq!((p.width, p.height, p.rgba.len()), (300, 100, 300 * 100 * 4));
        assert_eq!(p.rgba[..4], [200, 200, 200, 255]);
        let little = png_with_alpha(&[9; 20 * 10 * 4], 20, 10);
        assert_eq!(small(&little, 300, 300).map(|p| (p.width, p.height)), Some((20, 10)), "a small one is not blown up");
    }

    #[test]
    fn what_is_no_picture_is_left_alone() {
        let whole = png(&[7; 40 * 40 * 3], 40, 40);
        for bad in [&b""[..], b"<html>not found</html>", b"GIF89a", &whole[..whole.len() / 2]] {
            assert_eq!(small(bad, 100, 100), None);
        }
        // One that says it is larger than anything that is read.
        let mut huge = whole.clone();
        huge[16..20].copy_from_slice(&60000u32.to_be_bytes());
        assert_eq!(small(&huge, 100, 100), None);
    }
}
