//! A small animated GIF writer, for turntables and motion recordings.

/// The colours of a picture are counted in cells of this many bits a channel.
const BITS: u32 = 5;
const CELLS: usize = 1 << (3 * BITS);

fn cell(rgb: &[u8]) -> usize {
    rgb.iter().fold(0, |n, v| (n << BITS) | usize::from(v >> (8 - BITS)))
}

/// The 256 colours that the pictures need most, and for each cell the one
/// that is nearest to it.
///
/// All colours begin in one box. The box whose colours differ most is cut in
/// two where the halves differ least, until there are enough.
fn palette(frames: &[Vec<u8>]) -> (Vec<[u8; 3]>, Vec<u8>) {
    /// How many pixels, the sum of their colours, and the cell.
    type Count = (f64, [f64; 3], usize);
    let mut counts = vec![(0u64, [0u64; 3]); CELLS];
    for rgb in frames.iter().flat_map(|f| f.chunks_exact(3)) {
        let c = &mut counts[cell(rgb)];
        c.0 += 1;
        for (sum, v) in c.1.iter_mut().zip(rgb) {
            *sum += u64::from(*v);
        }
    }
    let all: Vec<Count> = counts.iter().enumerate().filter(|(_, c)| c.0 > 0).map(|(i, c)| (c.0 as f64, c.1.map(|v| v as f64), i)).collect();
    let middle = |b: &[Count]| {
        let n: f64 = b.iter().map(|c| c.0).sum();
        [0, 1, 2].map(|k| b.iter().map(|c| c.1[k]).sum::<f64>() / n.max(1.0))
    };
    // How far the colours of a box are from its middle, along each channel.
    let spread = |b: &[Count]| {
        let m = middle(b);
        [0, 1, 2].map(|k| b.iter().map(|c| c.0 * (c.1[k] / c.0 - m[k]).powi(2)).sum::<f64>())
    };
    let mut boxes: Vec<(Vec<Count>, [f64; 3])> = vec![(all.clone(), spread(&all))];
    while boxes.len() < 256 {
        let worst = |s: &[f64; 3]| s[0].max(s[1]).max(s[2]);
        let Some(i) = (0..boxes.len()).filter(|i| boxes[*i].0.len() > 1).max_by(|a, b| worst(&boxes[*a].1).total_cmp(&worst(&boxes[*b].1))) else { break };
        let (mut low, s) = boxes.swap_remove(i);
        let k = (0..3).max_by(|a, b| s[*a].total_cmp(&s[*b])).unwrap_or(0);
        let m = middle(&low)[k];
        low.sort_by(|a, b| (a.1[k] / a.0).total_cmp(&(b.1[k] / b.0)));
        let at = low.partition_point(|c| c.1[k] / c.0 <= m).clamp(1, low.len() - 1);
        let high = low.split_off(at);
        for b in [low, high] {
            let s = spread(&b);
            boxes.push((b, s));
        }
    }
    let colours: Vec<[u8; 3]> = boxes.iter().filter(|b| !b.0.is_empty()).map(|b| middle(&b.0).map(|v| v.round() as u8)).collect();
    let mut near = vec![0u8; CELLS];
    for c in &all {
        let of = c.1.map(|v| v / c.0);
        let far = |p: &[u8; 3]| (0..3).map(|k| (of[k] - f64::from(p[k])).powi(2)).sum::<f64>();
        near[c.2] = (0..colours.len()).min_by(|a, b| far(&colours[*a]).total_cmp(&far(&colours[*b]))).unwrap_or(0) as u8;
    }
    (colours, near)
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
    let (colours, near) = palette(frames);
    let mut table: Vec<u8> = colours.into_iter().flatten().collect();
    table.resize(768, 0);
    out.extend(table);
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
        let indices: Vec<u8> = frame.chunks_exact(3).map(|rgb| near[cell(rgb)]).collect();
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
    }

    #[test]
    fn the_colours_are_those_of_the_picture() {
        // Few colours stay as they are, however close they are together.
        let few = [[46u8, 42, 51], [60, 60, 68], [184, 189, 198], [217, 164, 65]];
        let frame: Vec<u8> = (0..4000).flat_map(|i| few[i % 97 % 4]).collect();
        let (colours, near) = palette(&[frame]);
        assert!(few.iter().all(|c| colours[usize::from(near[cell(c)])] == *c), "{colours:?}");
        // Of many, each pixel finds one that is close to it.
        let many: Vec<u8> = (0..60_000u32).flat_map(|i| [(i % 251) as u8, (i / 251 % 241) as u8, 90]).collect();
        let (colours, near) = palette(std::slice::from_ref(&many));
        assert_eq!(colours.len(), 256);
        let off = many.chunks_exact(3).map(|p| (0..3).map(|k| p[k].abs_diff(colours[usize::from(near[cell(p)])][k])).max().unwrap()).max().unwrap();
        assert!(off < 24, "{off}");
        assert!(palette(&[]).0.is_empty());
    }
}
