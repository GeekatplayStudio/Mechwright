//! A small animated GIF writer, for turntables and motion recordings.

/// Colours per channel in the fixed palette: 6 x 7 x 6 = 252.
const LEVELS: [u32; 3] = [6, 7, 6];

fn palette() -> Vec<u8> {
    let mut out = Vec::with_capacity(768);
    for r in 0..LEVELS[0] {
        for g in 0..LEVELS[1] {
            for b in 0..LEVELS[2] {
                out.extend([(r * 255 / (LEVELS[0] - 1)) as u8, (g * 255 / (LEVELS[1] - 1)) as u8, (b * 255 / (LEVELS[2] - 1)) as u8]);
            }
        }
    }
    out.resize(768, 0);
    out
}

fn nearest(rgb: &[u8]) -> u8 {
    let level = |v: u8, n: u32| (u32::from(v) * (n - 1) + 127) / 255;
    (level(rgb[0], LEVELS[0]) * LEVELS[1] * LEVELS[2] + level(rgb[1], LEVELS[1]) * LEVELS[2] + level(rgb[2], LEVELS[2])) as u8
}

/// GIF's variable-width LZW, with 8-bit symbols.
fn lzw(indices: &[u8]) -> Vec<u8> {
    const CLEAR: u16 = 256;
    const END: u16 = 257;
    let (mut out, mut bits, mut count) = (Vec::new(), 0u32, 0u32);
    let mut emit = |code: u16, size: u32, out: &mut Vec<u8>| {
        bits |= u32::from(code) << count;
        count += size;
        while count >= 8 {
            out.push(bits as u8);
            bits >>= 8;
            count -= 8;
        }
    };
    let mut table: std::collections::HashMap<(u16, u8), u16> = std::collections::HashMap::new();
    let (mut size, mut next) = (9u32, 258u16);
    emit(CLEAR, size, &mut out);
    let mut current: Option<u16> = None;
    for &pixel in indices {
        let Some(prefix) = current else {
            current = Some(u16::from(pixel));
            continue;
        };
        if let Some(&code) = table.get(&(prefix, pixel)) {
            current = Some(code);
            continue;
        }
        emit(prefix, size, &mut out);
        if next < 4096 {
            table.insert((prefix, pixel), next);
            if u32::from(next) == (1 << size) && size < 12 {
                size += 1;
            }
            next += 1;
        } else {
            emit(CLEAR, size, &mut out);
            table.clear();
            size = 9;
            next = 258;
        }
        current = Some(u16::from(pixel));
    }
    if let Some(prefix) = current {
        emit(prefix, size, &mut out);
    }
    emit(END, size, &mut out);
    // Flush what is left of the last byte.
    emit(0, 7, &mut out);
    out
}

/// Frames of `width * height * 3` RGB bytes as a looping GIF, each shown
/// for `delay_ms`.
pub fn animation(frames: &[Vec<u8>], width: u32, height: u32, delay_ms: u32) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend(b"GIF89a");
    out.extend((width as u16).to_le_bytes());
    out.extend((height as u16).to_le_bytes());
    out.extend([0xF7, 0, 0]); // global palette of 256 colours
    out.extend(palette());
    out.extend([0x21, 0xFF, 11]);
    out.extend(b"NETSCAPE2.0");
    out.extend([3, 1, 0, 0, 0]); // loop for ever
    let delay = ((delay_ms / 10).clamp(2, 6000) as u16).to_le_bytes();
    for frame in frames {
        out.extend([0x21, 0xF9, 4, 0, delay[0], delay[1], 0, 0]);
        out.push(0x2C);
        out.extend([0, 0, 0, 0]);
        out.extend((width as u16).to_le_bytes());
        out.extend((height as u16).to_le_bytes());
        out.push(0);
        out.push(8); // LZW starts with 8-bit symbols
        let indices: Vec<u8> = frame.chunks_exact(3).map(nearest).collect();
        for block in lzw(&indices).chunks(255) {
            out.push(block.len() as u8);
            out.extend(block);
        }
        out.push(0);
    }
    out.push(0x3B);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Decode LZW the way a viewer does, to check the encoder.
    fn unlzw(data: &[u8]) -> Vec<u8> {
        let (mut out, mut table): (Vec<u8>, Vec<Vec<u8>>) = (Vec::new(), Vec::new());
        let reset = |table: &mut Vec<Vec<u8>>| {
            table.clear();
            table.extend((0..=255u8).map(|b| vec![b]));
            table.extend([Vec::new(), Vec::new()]);
        };
        reset(&mut table);
        let (mut size, mut bits, mut count, mut previous): (u32, u32, u32, Option<Vec<u8>>) = (9, 0, 0, None);
        for &byte in data {
            bits |= u32::from(byte) << count;
            count += 8;
            while count >= size {
                let code = (bits & ((1 << size) - 1)) as usize;
                bits >>= size;
                count -= size;
                if code == 256 {
                    reset(&mut table);
                    size = 9;
                    previous = None;
                    continue;
                }
                if code == 257 {
                    return out;
                }
                let entry = if code < table.len() {
                    table[code].clone()
                } else {
                    let mut e = previous.clone().unwrap();
                    e.push(e[0]);
                    e
                };
                out.extend(&entry);
                if let Some(mut p) = previous.take() {
                    if table.len() < 4096 {
                        p.push(entry[0]);
                        table.push(p);
                    }
                }
                if table.len() == (1 << size) - 0 && size < 12 {
                    size += 1;
                }
                previous = Some(entry);
            }
        }
        out
    }

    #[test]
    fn pixels_survive_compression_and_the_file_is_framed() {
        let mut state = 7u32;
        let pixels: Vec<u8> = (0..20_000)
            .map(|i| {
                state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                if i % 50 < 30 { 3 } else { (state >> 16) as u8 }
            })
            .collect();
        assert_eq!(unlzw(&lzw(&pixels)), pixels);
        let frame = vec![200u8; 4 * 3 * 3];
        let file = animation(&[frame.clone(), frame], 4, 3, 80);
        assert!(file.starts_with(b"GIF89a") && file.ends_with(&[0x3B]));
        assert_eq!(nearest(&[255, 255, 255]), 251);
    }
}
