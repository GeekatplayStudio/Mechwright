//! The text of a STEP file (ISO 10303-21) as numbered entities.

use std::collections::HashMap;

use glam::DVec3;

use crate::{KernelError, Result};

/// Lists inside lists deeper than this are not read: no real file has them.
const DEEP: usize = 40;

#[derive(Clone, Debug, PartialEq)]
pub enum Arg {
    Ref(u64),
    Num(f64),
    Text(String),
    /// `.T.` and the like, without its points; also a bare word.
    Word(String),
    List(Vec<Arg>),
    /// `LENGTH_MEASURE(25.4)`.
    Typed(String, Vec<Arg>),
    /// `$` and `*`.
    None,
}

/// One kind of an entity and what it holds.
pub type Record = (String, Vec<Arg>);

pub struct File {
    /// Mostly one record; several when an entity is of many kinds at once.
    all: HashMap<u64, Vec<Record>>,
    order: Vec<u64>,
}

struct Scan<'a> {
    s: &'a [u8],
    at: usize,
}

fn bad(what: &str) -> KernelError {
    KernelError::Io(format!("this STEP file cannot be read: {what}"))
}

impl Scan<'_> {
    fn peek(&self) -> u8 {
        self.s.get(self.at).copied().unwrap_or(0)
    }
    /// Past blanks and comments.
    fn skip(&mut self) {
        loop {
            while self.peek().is_ascii_whitespace() {
                self.at += 1;
            }
            if !self.s[self.at.min(self.s.len())..].starts_with(b"/*") {
                return;
            }
            let end = self.s[self.at..].windows(2).position(|w| w == b"*/");
            self.at = end.map_or(self.s.len(), |e| self.at + e + 2);
        }
    }
    fn word(&mut self) -> String {
        let from = self.at;
        while self.peek().is_ascii_alphanumeric() || matches!(self.peek(), b'_' | b'-' | b'!') {
            self.at += 1;
        }
        String::from_utf8_lossy(&self.s[from..self.at]).to_ascii_uppercase()
    }
    fn number(&mut self) -> Option<u64> {
        let from = self.at;
        while self.peek().is_ascii_digit() {
            self.at += 1;
        }
        std::str::from_utf8(&self.s[from..self.at]).ok()?.parse().ok()
    }
    /// From the opening quote to past the closing one; a doubled quote is one.
    fn text(&mut self) -> String {
        self.at += 1;
        let mut out = Vec::new();
        while self.at < self.s.len() {
            if self.peek() == b'\'' {
                self.at += 1;
                if self.peek() != b'\'' {
                    break;
                }
            }
            out.push(self.peek());
            self.at += 1;
        }
        // Not by the book, but many programs write letters as they are.
        plain(&String::from_utf8(out).unwrap_or_else(|e| e.as_bytes().iter().map(|b| char::from(*b)).collect()))
    }
    /// What is between brackets, from the opening one to past the closing one.
    fn list(&mut self, deep: usize) -> Result<Vec<Arg>> {
        if deep > DEEP {
            return Err(bad("its lists are too deep"));
        }
        self.at += 1;
        let mut out = Vec::new();
        loop {
            self.skip();
            match self.peek() {
                b')' => {
                    self.at += 1;
                    return Ok(out);
                }
                b',' => self.at += 1,
                b'(' => out.push(Arg::List(self.list(deep + 1)?)),
                b'\'' => out.push(Arg::Text(self.text())),
                b'#' => {
                    self.at += 1;
                    out.push(Arg::Ref(self.number().ok_or_else(|| bad("a reference has no number"))?));
                }
                b'$' | b'*' => {
                    self.at += 1;
                    out.push(Arg::None);
                }
                b'"' => {
                    self.at += 1;
                    while self.at < self.s.len() && self.peek() != b'"' {
                        self.at += 1;
                    }
                    self.at += 1;
                    out.push(Arg::None);
                }
                b'.' if !self.s.get(self.at + 1).is_some_and(u8::is_ascii_digit) => {
                    self.at += 1;
                    let word = self.word();
                    if self.peek() == b'.' {
                        self.at += 1;
                    }
                    out.push(Arg::Word(word));
                }
                c if c.is_ascii_digit() || matches!(c, b'-' | b'+' | b'.') => {
                    let from = self.at;
                    while matches!(self.peek(), b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E') {
                        self.at += 1;
                    }
                    let n: f64 = std::str::from_utf8(&self.s[from..self.at]).ok().and_then(|t| t.parse().ok()).ok_or_else(|| bad("a number is garbled"))?;
                    out.push(Arg::Num(n));
                }
                c if c.is_ascii_alphabetic() || c == b'!' => {
                    let name = self.word();
                    self.skip();
                    out.push(if self.peek() == b'(' { Arg::Typed(name, self.list(deep + 1)?) } else { Arg::Word(name) });
                }
                0 => return Err(bad("it ends in the middle")),
                _ => return Err(bad("it has a sign that does not belong there")),
            }
        }
    }
}

/// Letters that were written by number, `\X2\0416\X0\`, as letters.
fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('\\') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let wide = |from: usize, size: usize| -> Option<(String, usize)> {
            let end = tail.find("\\X0\\")?;
            let hex = tail.get(from..end)?.as_bytes();
            let units: Option<Vec<u32>> = hex.chunks(size).map(|c| u32::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok()).collect();
            let text = if size == 4 { String::from_utf16_lossy(&units?.iter().map(|u| *u as u16).collect::<Vec<_>>()) } else { units?.into_iter().filter_map(char::from_u32).collect() };
            Some((text, end + 4))
        };
        let found = if tail.starts_with("\\X2\\") {
            wide(4, 4)
        } else if tail.starts_with("\\X4\\") {
            wide(4, 8)
        } else if tail.starts_with("\\X\\") {
            tail.get(3..5).and_then(|h| u8::from_str_radix(h, 16).ok()).map(|b| (char::from(b).to_string(), 5))
        } else if tail.starts_with("\\S\\") {
            tail[3..].chars().next().filter(char::is_ascii).map(|c| (char::from(c as u8 | 0x80).to_string(), 4))
        } else if tail.starts_with("\\\\") {
            Some(("\\".into(), 2))
        } else {
            None
        };
        let (text, by) = found.unwrap_or(("\\".into(), 1));
        out.push_str(&text);
        rest = &tail[by..];
    }
    out + rest
}

impl File {
    pub fn read(bytes: &[u8]) -> Result<File> {
        let start = bytes.windows(13).take(4096).position(|w| w == b"ISO-10303-21;").ok_or_else(|| bad("it does not begin like one"))?;
        let mut scan = Scan { s: bytes, at: start + 13 };
        let mut file = File { all: HashMap::new(), order: Vec::new() };
        loop {
            scan.skip();
            match scan.peek() {
                0 => break,
                b'#' => {
                    scan.at += 1;
                    let id = scan.number().ok_or_else(|| bad("an entity has no number"))?;
                    scan.skip();
                    if scan.peek() != b'=' {
                        return Err(bad(&format!("#{id} is garbled")));
                    }
                    scan.at += 1;
                    scan.skip();
                    let many = scan.peek() == b'(';
                    scan.at += usize::from(many);
                    let mut records = Vec::new();
                    loop {
                        scan.skip();
                        if scan.peek() == b')' && many {
                            scan.at += 1;
                            break;
                        }
                        let name = scan.word();
                        scan.skip();
                        if name.is_empty() || scan.peek() != b'(' {
                            return Err(bad(&format!("#{id} is garbled")));
                        }
                        records.push((name, scan.list(0)?));
                        if !many {
                            break;
                        }
                    }
                    if file.all.insert(id, records).is_none() {
                        file.order.push(id);
                    }
                }
                b'\'' => {
                    scan.text();
                }
                // Names of sections and what is in the header.
                _ => scan.at += 1,
            }
        }
        if file.all.is_empty() {
            return Err(bad("it holds nothing"));
        }
        Ok(file)
    }

    /// The entities of these kinds, in the order of the file.
    pub fn of<'a>(&'a self, kinds: &'a [&str]) -> impl Iterator<Item = u64> + 'a {
        self.order.iter().copied().filter(move |id| kinds.iter().any(|k| self.get(*id, k).is_some()))
    }
    pub fn order(&self) -> impl Iterator<Item = u64> + '_ {
        self.order.iter().copied()
    }
    pub fn records(&self, id: u64) -> &[Record] {
        self.all.get(&id).map_or(&[], Vec::as_slice)
    }
    /// What an entity holds as one of its kinds.
    pub fn get(&self, id: u64, kind: &str) -> Option<&[Arg]> {
        self.records(id).iter().find(|r| r.0 == kind).map(|r| r.1.as_slice())
    }
    /// The only kind of a simple entity; empty for one of many kinds.
    pub fn kind(&self, id: u64) -> (&str, &[Arg]) {
        match self.records(id) {
            [one] => (&one.0, &one.1),
            _ => ("", &[]),
        }
    }
    /// The three coordinates of a point or direction; what is missing is 0.
    pub fn xyz(&self, id: u64) -> Option<DVec3> {
        let (name, args) = self.kind(id);
        if name != "CARTESIAN_POINT" && name != "DIRECTION" {
            return None;
        }
        let mut out = [0.0; 3];
        for (o, a) in out.iter_mut().zip(args.get(1)?.list()?) {
            *o = a.num()?;
        }
        Some(DVec3::from_array(out)).filter(|p| p.is_finite())
    }
}

impl Arg {
    pub fn id(&self) -> Option<u64> {
        if let Arg::Ref(n) = self { Some(*n) } else { None }
    }
    /// A number, also one that says what it measures.
    pub fn num(&self) -> Option<f64> {
        match self {
            Arg::Num(n) => Some(*n),
            Arg::Typed(_, l) => l.first()?.num(),
            _ => None,
        }
    }
    pub fn text(&self) -> Option<&str> {
        if let Arg::Text(t) = self { Some(t) } else { None }
    }
    pub fn list(&self) -> Option<&[Arg]> {
        if let Arg::List(l) = self { Some(l) } else { None }
    }
    pub fn is(&self, word: &str) -> bool {
        matches!(self, Arg::Word(w) if w == word)
    }
    pub fn ids(&self) -> Vec<u64> {
        self.list().unwrap_or(&[]).iter().filter_map(Arg::id).collect()
    }
    pub fn nums(&self) -> Option<Vec<f64>> {
        self.list()?.iter().map(Arg::num).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entities_are_read_whatever_they_look_like() {
        let text = "ISO-10303-21;\nHEADER;FILE_NAME('a;#1=b''','',(''));ENDSEC;\nDATA;\n/* #7=NOT(); */#1 = CARTESIAN_POINT ( '' , ( 1.E-1 ,\r\n -2. , .5 ) ) ;\n#2=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.));#3=P('\\X2\\0416\\X0\\\\X\\E9 it''s',$,LENGTH_MEASURE(25.4),.T.,(#1,#2));ENDSEC;END-ISO-10303-21;";
        let f = File::read(text.as_bytes()).unwrap();
        assert_eq!(f.xyz(1), Some(DVec3::new(0.1, -2.0, 0.5)));
        assert_eq!(f.records(2).len(), 3);
        assert!(f.get(2, "SI_UNIT").unwrap()[0].is("MILLI"));
        let (name, args) = f.kind(3);
        assert_eq!((name, args[0].text(), args[2].num(), args[4].ids()), ("P", Some("Жé it's"), Some(25.4), vec![1, 2]));
        assert!(args[3].is("T") && f.records(7).is_empty());
        for (bytes, name) in [(b"ISO-10303-21;#1=P('Stra\xdfe');".as_slice(), "Straße"), ("ISO-10303-21;#1=P('Straße');".as_bytes(), "Straße")] {
            assert_eq!(File::read(bytes).unwrap().kind(1).1[0].text(), Some(name));
        }
    }

    #[test]
    fn what_is_no_step_file_says_so() {
        for text in ["", "solid", "ISO-10303-21;DATA;", "ISO-10303-21;DATA;#1=A((((", "ISO-10303-21;#1=A(1;", "ISO-10303-21;#=A();", &format!("ISO-10303-21;#1=A({});", "(".repeat(100_000))] {
            assert!(File::read(text.as_bytes()).is_err(), "{}", &text[..text.len().min(40)]);
        }
    }
}
