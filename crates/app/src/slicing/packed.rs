//! The presets of a maker as OrcaSlicer ships them since version 2.5: one
//! file with a list of the setting names, and after it each preset as
//! numbers into that list with their values.

use serde_json::Value;

use super::presets::{Preset, Presets};

const MARK: &[u8] = b"ZCRO";
const VERSION: u32 = 2;
/// Set in the type of a setting that holds a list.
const LIST: u16 = 0x4000;

struct Reader<'a> {
    left: &'a [u8],
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (now, rest) = self.left.split_at_checked(n)?;
        self.left = rest;
        Some(now)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn i32(&mut self) -> Option<i32> {
        Some(i32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn f64(&mut self) -> Option<f64> {
        Some(f64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    /// A count that the rest of the file has room for.
    fn count(&mut self) -> Option<usize> {
        let n = u64::from_le_bytes(self.take(8)?.try_into().ok()?);
        usize::try_from(n).ok().filter(|n| *n <= self.left.len())
    }

    fn text(&mut self) -> Option<String> {
        let n = self.count()?;
        Some(String::from_utf8_lossy(self.take(n)?).into_owned())
    }

    fn list<T>(&mut self, mut one: impl FnMut(&mut Self) -> Option<T>) -> Option<Vec<T>> {
        (0..self.count()?).map(|_| one(self)).collect()
    }
}

/// A number as the presets in text write it, `nil` for none.
fn number(n: f64) -> String {
    if n.is_nan() { "nil".into() } else { format!("{n}") }
}

fn whole(n: i32) -> String {
    if n == i32::MAX { "nil".into() } else { n.to_string() }
}

fn one(r: &mut Reader, kind: u16) -> Option<String> {
    Some(match kind {
        1 => number(r.f64()?),
        2 => whole(r.i32()?),
        3 => r.text()?,
        4 => percent(r.f64()?, true),
        5 => percent(r.f64()?, r.u8()? != 0),
        6 => format!("{}x{}", number(r.f64()?), number(r.f64()?)),
        7 => format!("{}x{}x{}", number(r.f64()?), number(r.f64()?), number(r.f64()?)),
        8 => match r.u8()? {
            u8::MAX => "nil".into(),
            n => n.to_string(),
        },
        _ => return None,
    })
}

fn percent(n: f64, is: bool) -> String {
    if is && !n.is_nan() { format!("{n}%") } else { number(n) }
}

fn value(r: &mut Reader, kind: u16, names: &[String]) -> Option<Value> {
    let (is_list, base) = (kind & LIST != 0, kind & !LIST);
    let mut all = match base {
        9 => {
            let n = r.u32()?;
            (0..n).map(|_| match r.u16()? {
                0 => r.i32().map(whole),
                i => names.get(i as usize).cloned(),
            }).collect::<Option<Vec<_>>>()?
        }
        10 => r.list(|r| r.list(|r| one(r, 6)).map(|w| w.join(",")))?,
        11 => r.list(|r| r.list(|r| one(r, 2)).map(|w| w.join(",")))?,
        _ if is_list => r.list(|r| one(r, base))?,
        // A text on its own is read with its escapes, one in a list is not.
        3 => vec![r.text()?.replace('\\', "\\\\")],
        _ => vec![one(r, base)?],
    };
    Some(if is_list { all.into() } else { all.pop()?.into() })
}

/// The printers of the maker come before the presets and are not needed.
fn skip_makers(r: &mut Reader) -> Option<()> {
    r.list(|r| {
        for _ in 0..3 {
            r.text()?;
        }
        // The version of the presets, in three numbers and two words, is a text.
        for _ in 0..3 {
            r.text()?;
        }
        r.list(|r| {
            for _ in 0..3 {
                r.text()?;
            }
            r.u8()?;
            r.text()?;
            for _ in 0..3 {
                r.list(Reader::text)?;
            }
            for _ in 0..9 {
                r.text()?;
            }
            Some(())
        })?;
        r.list(Reader::text)?;
        r.list(Reader::text)?;
        Some(())
    })?;
    Some(())
}

/// Add the presets in such a file. Nothing is added from one that is not as
/// expected.
pub fn add(file: &[u8], to: &mut Presets) -> Option<()> {
    let mut r = Reader { left: file };
    let (mark, version, size) = (r.take(4)?, r.u32()?, r.count()?);
    r.u32()?;
    if mark != MARK || version != VERSION || size != r.left.len() || r.u32()? != VERSION {
        return None;
    }
    r.text()?;
    r.text()?;
    let (keys, kinds, names) = (r.list(Reader::text)?, r.list(Reader::u16)?, r.list(Reader::text)?);
    skip_makers(&mut r)?;
    let mut found = Vec::new();
    for kind in ["process", "filament", "machine"] {
        for _ in 0..r.u32()? {
            let name = r.text()?;
            r.text()?;
            let mut preset = Preset::new();
            for _ in 0..r.u32()? {
                let i = r.u16()? as usize;
                preset.insert(keys.get(i)?.clone(), value(&mut r, *kinds.get(i)?, &names)?);
            }
            preset.insert("inherits".into(), r.text()?.into());
            preset.insert("include".into(), r.list(Reader::text)?.into());
            r.text()?;
            for key in ["instantiation", "setting_id", "filament_id"] {
                preset.insert(key.into(), r.text()?.into());
            }
            r.list(Reader::text)?;
            found.push((kind, name, preset));
        }
    }
    for (kind, name, preset) in found {
        to.add(kind, name, preset);
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn text(s: &str) -> Vec<u8> {
        [&(s.len() as u64).to_le_bytes()[..], s.as_bytes()].concat()
    }

    fn list(all: &[Vec<u8>]) -> Vec<u8> {
        [&(all.len() as u64).to_le_bytes()[..], &all.concat()].concat()
    }

    /// A file as OrcaSlicer writes it, with one print setting, no filament
    /// and one printer.
    fn file() -> Vec<u8> {
        let words = |all: &[&str]| list(&all.iter().map(|s| text(s)).collect::<Vec<_>>());
        let keys: [(&str, u16); 8] = [("height", 1), ("temps", 2 | LIST), ("start", 3), ("area", 6 | LIST), ("fill", 4), ("on", 8 | LIST), ("seam", 9), ("width", 5)];
        let model = [words(&[])[8..].to_vec(), text("m"), text("M"), text("m1"), vec![0], text("f"), words(&["0.4"]), words(&["x", "y"]), words(&[]), (0..9).flat_map(|_| text("")).collect()].concat();
        let maker = [text("Maker"), text("Maker"), text("Maker"), text("1.2.3"), text(""), text(""), list(&[model]), words(&["x"]), words(&[])].concat();
        let preset = |name: &str, from: &str, values: Vec<Vec<u8>>| [text(name), text("sub.json"), (values.len() as u32).to_le_bytes().to_vec(), values.concat(), text(from), words(&[]), text("about"), text("true"), text("S1"), text("F1"), words(&[])].concat();
        let at = |i: u16, v: Vec<u8>| [i.to_le_bytes().to_vec(), v].concat();
        let number = |n: f64| n.to_le_bytes().to_vec();
        let print = preset("0.2", "", vec![at(0, number(0.2)), at(4, number(15.0)), at(6, [1u32.to_le_bytes().to_vec(), 1u16.to_le_bytes().to_vec()].concat()), at(7, [number(0.45), vec![0]].concat())]);
        let printer = preset("K", "base", vec![
            at(1, list(&[220i32.to_le_bytes().to_vec(), i32::MAX.to_le_bytes().to_vec()])),
            at(2, text("G28\nM117 \\n")),
            at(3, list(&[[number(0.0), number(0.0)].concat(), [number(220.0), number(215.5)].concat()])),
            at(5, list(&[vec![1], vec![255]])),
        ]);
        let body = [
            VERSION.to_le_bytes().to_vec(), text("Maker"), text("1.2.3"),
            words(&keys.map(|k| k.0)), list(&keys.map(|k| k.1.to_le_bytes().to_vec())), words(&["", "back"]),
            list(&[maker]),
            1u32.to_le_bytes().to_vec(), print, 0u32.to_le_bytes().to_vec(), 1u32.to_le_bytes().to_vec(), printer,
            0u64.to_le_bytes().to_vec(),
        ].concat();
        [MARK, &VERSION.to_le_bytes(), &(body.len() as u64).to_le_bytes(), &[0; 4], &body].concat()
    }

    #[test]
    fn packed_presets_are_read() {
        let mut all = Presets::default();
        add(&file(), &mut all).unwrap();
        let print = all.raw("process", "0.2").unwrap();
        assert_eq!((&print["height"], &print["fill"], &print["seam"], &print["width"]), (&json!("0.2"), &json!("15%"), &json!("back"), &json!("0.45")));
        let printer = all.raw("machine", "K").unwrap();
        assert_eq!((&printer["temps"], &printer["area"], &printer["on"]), (&json!(["220", "nil"]), &json!(["0x0", "220x215.5"]), &json!(["1", "nil"])));
        // What is escaped once more is read as it was.
        assert_eq!(printer["start"], json!("G28\nM117 \\\\n"));
        assert_eq!((&printer["inherits"], &printer["filament_id"]), (&json!("base"), &json!("F1")));
    }

    #[test]
    fn nothing_is_taken_from_a_broken_file() {
        let whole = file();
        for broken in [&whole[..whole.len() - 1], &whole[..30], &[][..], &[&b"XXXX"[..], &whole[4..]].concat()] {
            let mut all = Presets::default();
            assert!(add(broken, &mut all).is_none());
            assert!(!all.has("machine", "K") && !all.has("process", "0.2"));
        }
        // Damage inside is found too, and never ends in a panic.
        for i in 20..whole.len() {
            let mut bad = whole.clone();
            bad[i] = 0xFF;
            let _ = add(&bad, &mut Presets::default());
        }
    }
}
