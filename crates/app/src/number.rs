//! Numbers as people type them: sums, inches, a comma for the point. Every
//! number field of the window is made here, so that it works in all of them.

use eframe::egui::DragValue;
use eframe::emath::Numeric;

/// A field for a length. Without a unit the number is in millimetres.
pub fn mm<N: Numeric>(value: &mut N) -> DragValue<'_> {
    DragValue::new(value).custom_parser(length)
}

/// A field for any other number: a count, an angle, a share.
pub fn plain<N: Numeric>(value: &mut N) -> DragValue<'_> {
    DragValue::new(value).custom_parser(number)
}

/// A field for a number that is shown with `unit` behind it. Lengths carry
/// " mm" or nothing.
pub fn in_unit<'a, N: Numeric>(value: &'a mut N, unit: &str) -> DragValue<'a> {
    if matches!(unit.trim(), "" | "mm") { mm(value) } else { plain(value) }
}

/// Read what was typed into a field that is shown with `unit`.
pub fn by_unit(text: &str, unit: &str) -> Option<f64> {
    read(text, matches!(unit.trim(), "" | "mm"))
}

/// Read a length in millimetres: `40/2`, `12+0.2`, `1in`, `1 1/2"`, `2,5 cm`.
pub fn length(text: &str) -> Option<f64> {
    read(text, true)
}

/// Read a number without a length unit: `360/7`, `45°`.
pub fn number(text: &str) -> Option<f64> {
    read(text, false)
}

fn read(text: &str, length: bool) -> Option<f64> {
    let mut r = Reader { text: text.chars().collect(), at: 0, length, deep: 0 };
    let value = r.sum()?;
    r.space();
    (r.at == r.text.len() && value.is_finite()).then_some(value)
}

struct Reader {
    text: Vec<char>,
    at: usize,
    length: bool,
    deep: u8,
}

impl Reader {
    fn peek(&self) -> Option<char> {
        self.text.get(self.at).copied()
    }

    fn space(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.at += 1;
        }
    }

    /// Take the next sign if it is one of these.
    fn take(&mut self, any: &[char]) -> Option<char> {
        self.space();
        let c = self.peek().filter(|c| any.contains(c))?;
        self.at += 1;
        Some(c)
    }

    fn sum(&mut self) -> Option<f64> {
        let mut total = self.product()?;
        while let Some(sign) = self.take(&['+', '-', '−']) {
            let next = self.product()?;
            total = if sign == '+' { total + next } else { total - next };
        }
        Some(total)
    }

    fn product(&mut self) -> Option<f64> {
        let mut total = self.signed()?;
        while let Some(sign) = self.take(&['*', '×', '·', '/', '÷', ':']) {
            let next = self.signed()?;
            total = if matches!(sign, '/' | '÷' | ':') { total / next } else { total * next };
        }
        Some(total)
    }

    fn signed(&mut self) -> Option<f64> {
        let mut minus = false;
        while let Some(sign) = self.take(&['+', '-', '−']) {
            minus ^= sign != '+';
        }
        let value = self.value()?;
        Some(if minus { -value } else { value })
    }

    fn value(&mut self) -> Option<f64> {
        if self.take(&['(']).is_none() {
            return self.quantity();
        }
        // Far deeper than anyone types, and no way to use up the stack.
        self.deep += 1;
        let inside = if self.deep > 40 { None } else { self.sum() }?;
        self.deep -= 1;
        self.take(&[')'])?;
        Some(inside * self.unit()?.unwrap_or(1.0))
    }

    /// Digits with a point or a comma.
    fn digits(&mut self) -> Option<f64> {
        let start = self.at;
        while self.peek().is_some_and(|c| c.is_ascii_digit() || matches!(c, '.' | ',')) {
            self.at += 1;
        }
        let text: String = self.text[start..self.at].iter().map(|c| if *c == ',' { '.' } else { *c }).collect();
        text.parse().ok()
    }

    /// Try to read something; when it is not there, nothing is used up.
    fn attempt<T>(&mut self, read: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        let start = self.at;
        let found = read(self);
        if found.is_none() {
            self.at = start;
        }
        found
    }

    fn fraction(&mut self) -> Option<f64> {
        let top = self.digits()?;
        self.take(&['/'])?;
        self.space();
        Some(top / self.digits()?)
    }

    /// A number with its unit: `12`, `1in`, `1/2in`, `1 1/2 in`, `5ft 6in`.
    fn quantity(&mut self) -> Option<f64> {
        self.space();
        // A fraction and its unit belong together: 1/2in is half an inch.
        let half = self.attempt(|r| {
            let share = r.fraction()?;
            Some(share * r.unit()??)
        });
        let (mut value, with_unit) = match half {
            Some(value) => (value, true),
            None => {
                let mut n = self.digits()?;
                n += self
                    .attempt(|r| {
                        r.peek().filter(|c| c.is_whitespace())?;
                        r.space();
                        r.fraction()
                    })
                    .unwrap_or(0.0);
                let unit = self.unit()?;
                (n * unit.unwrap_or(1.0), unit.is_some())
            }
        };
        // Feet and inches go one after the other; a plain number has no
        // second part, so `2x3` is not 2 and 3 more.
        if with_unit && self.length {
            let more = self.attempt(|r| {
                r.space();
                r.peek().filter(char::is_ascii_digit)?;
                r.quantity()
            });
            value += more.unwrap_or(0.0);
        }
        Some(value)
    }

    /// What the number before it is measured in: `Some(None)` when nothing
    /// is said, `None` when it is not a unit that fits here.
    #[allow(clippy::option_option)]
    fn unit(&mut self) -> Option<Option<f64>> {
        let start = self.at;
        self.space();
        let mut name = String::new();
        while let Some(c) = self.peek().filter(|c| c.is_alphabetic() || matches!(c, '"' | '\'' | '″' | '′' | '”' | '’' | '°' | '%')) {
            name.extend(c.to_lowercase());
            self.at += 1;
        }
        if name.is_empty() {
            self.at = start;
            return Some(None);
        }
        let size = match (self.length, name.as_str()) {
            (true, "mm" | "мм") => 1.0,
            (true, "cm" | "см") => 10.0,
            (true, "m" | "м") => 1000.0,
            (true, "in" | "inch" | "inches" | "\"" | "″" | "”" | "''" | "дюйм" | "дюйма" | "дюймов") => 25.4,
            (true, "ft" | "foot" | "feet" | "'" | "′" | "’" | "фут" | "фута" | "футов") => 304.8,
            (true, "mil" | "thou") => 0.0254,
            (false, "°" | "deg" | "%" | "x" | "х") => 1.0,
            _ => return None,
        };
        Some(Some(size))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_units_and_commas_are_read() {
        for (text, mm) in [
            ("40", 40.0),
            ("40/2", 20.0),
            ("12+0.2", 12.2),
            ("12,5", 12.5),
            (".5", 0.5),
            ("1in", 25.4),
            ("1/2in", 12.7),
            ("1 1/2\"", 38.1),
            ("1in + 2", 27.4),
            ("5' 6\"", 1676.4),
            ("2 cm", 20.0),
            ("2,5см", 25.0),
            ("(40 - 2*1.2) / 2", 18.8),
            ("(1+1)in", 50.8),
            ("-3", -3.0),
            ("10 − 4", 6.0),
            ("3×4", 12.0),
            ("100/3/2", 100.0 / 6.0),
            (" 7 mm ", 7.0),
        ] {
            let got = length(text).unwrap_or_else(|| panic!("{text} is not read"));
            assert!((got - mm).abs() < 1e-9, "{text}: {got}");
        }
        assert_eq!((number("360/8"), number("45°"), number("50 %")), (Some(45.0), Some(45.0), Some(50.0)));
    }

    #[test]
    fn nonsense_is_refused_and_never_breaks() {
        for text in ["", " ", "4 5", "40/", "1/0", "abc", "1.2.3", "2 bananas", "(3", "3)", "*4", "1in2x", "45°", "5e", "∞"] {
            assert_eq!(length(text), None, "{text}");
        }
        assert_eq!(number("1in"), None);
        assert_eq!((number("2x3"), length("2x3"), number("2x")), (None, None, Some(2.0)));
        assert_eq!(length(&"(".repeat(100_000)), None);
        assert!(length(&"-".repeat(100_000)).is_none());
        // Anything at all may be typed.
        let signs: Vec<char> = "0123456789.,+-*/() inmft\"'°×−см%e".chars().collect();
        let mut n = 7u64;
        for _ in 0..20_000 {
            let text: String = (0..n % 12).map(|k| signs[(n >> (k * 5)) as usize % signs.len()]).collect();
            assert!(length(&text).is_none_or(f64::is_finite), "{text}");
            n = n.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        }
    }
}
