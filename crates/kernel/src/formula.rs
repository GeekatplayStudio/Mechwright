//! Sums as people type them: `40/2`, `1in + 2`, `2,5 cm`, and with the names
//! of variables in them: `wall*2`, `(width - 2*wall) / 3`.

/// What was made of a text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sum {
    /// `None` when it cannot be read or has no value.
    pub value: Option<f64>,
    /// The names in it, as they were typed.
    pub names: Vec<String>,
    /// The first name nobody knows.
    pub unknown: Option<String>,
    /// Where the names stand, counted in characters.
    spans: Vec<(usize, usize)>,
}

/// Read a sum. With `length` the units of lengths are understood, without it
/// those of angles and shares. `known` gives the value of a name.
pub fn read(text: &str, length: bool, known: &dyn Fn(&str) -> Option<f64>) -> Sum {
    let mut r = Reader { text: text.chars().collect(), at: 0, length, deep: 0, known, names: Vec::new(), unknown: None };
    let value = r.sum();
    r.space();
    let whole = r.at == r.text.len();
    let spans = std::mem::take(&mut r.names);
    Sum {
        value: value.filter(|v| whole && v.is_finite() && r.unknown.is_none()),
        names: spans.iter().map(|(a, b)| r.text[*a..*b].iter().collect()).collect(),
        unknown: r.unknown.filter(|_| whole),
        spans,
    }
}

/// Where the names stand, in a sum of lengths or of other numbers.
fn scan(text: &str) -> Vec<(usize, usize)> {
    let [a, b] = [true, false].map(|length| read(text, length, &|_| Some(1.0)).spans);
    if b.len() > a.len() { b } else { a }
}

/// The names in a sum, each as often as it stands there.
pub fn names(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    scan(text).into_iter().map(|(a, b)| chars[a..b].iter().collect()).collect()
}

/// It is more than a plain number.
pub fn has_names(text: &str) -> bool {
    !scan(text).is_empty()
}

/// Put something else in the place of a name, wherever it stands in `text`.
pub fn replace(text: &str, name: &str, by: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut at = 0;
    for (a, b) in scan(text) {
        let word: String = chars[a..b].iter().collect();
        if same(&word, name) {
            out.extend(&chars[at..a]);
            out.push_str(by);
            at = b;
        }
    }
    out.extend(&chars[at..]);
    out
}

/// Small and capital letters are the same name.
pub fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Something that can be a name: a letter first, then letters, digits and
/// `_`, and no unit.
pub fn is_name(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && chars.all(|c| c.is_alphanumeric() || c == '_')
        && unit_of(text, true).is_none()
        && unit_of(text, false).is_none()
}

/// How much a unit is, in millimetres or degrees.
fn unit_of(name: &str, length: bool) -> Option<f64> {
    Some(match (length, name.to_lowercase().as_str()) {
        (true, "mm" | "мм") => 1.0,
        (true, "cm" | "см") => 10.0,
        (true, "m" | "м") => 1000.0,
        (true, "in" | "inch" | "inches" | "\"" | "″" | "”" | "''" | "дюйм" | "дюйма" | "дюймов") => 25.4,
        (true, "ft" | "foot" | "feet" | "'" | "′" | "’" | "фут" | "фута" | "футов") => 304.8,
        (true, "mil" | "thou") => 0.0254,
        (false, "°" | "deg" | "%" | "x" | "х") => 1.0,
        _ => return None,
    })
}

struct Reader<'a> {
    text: Vec<char>,
    at: usize,
    length: bool,
    deep: u8,
    known: &'a dyn Fn(&str) -> Option<f64>,
    names: Vec<(usize, usize)>,
    unknown: Option<String>,
}

impl Reader<'_> {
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
            return if self.peek().is_some_and(|c| c.is_alphabetic() || c == '_') { Some(self.named()) } else { self.quantity() };
        }
        // Far deeper than anyone types, and no way to use up the stack.
        self.deep += 1;
        let inside = if self.deep > 40 { None } else { self.sum() }?;
        self.deep -= 1;
        self.take(&[')'])?;
        Some(inside * self.unit()?.unwrap_or(1.0))
    }

    /// The value of a name. One nobody knows counts as 1 for now, so that
    /// the rest is read as well.
    fn named(&mut self) -> f64 {
        let start = self.at;
        while self.peek().is_some_and(|c| c.is_alphanumeric() || c == '_') {
            self.at += 1;
        }
        self.names.push((start, self.at));
        let name: String = self.text[start..self.at].iter().collect();
        (self.known)(&name).unwrap_or_else(|| {
            self.unknown.get_or_insert(name);
            1.0
        })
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
        Some(Some(unit_of(&name, self.length)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(name: &str) -> Option<f64> {
        [("wall", 2.0), ("breite", 40.0), ("высота", 15.0), ("n_2", 6.0)].iter().find(|(n, _)| same(n, name)).map(|(_, v)| *v)
    }

    #[test]
    fn names_stand_for_their_values() {
        for (text, length, want) in [
            ("wall", true, 2.0),
            ("Wall*2 + 1in", true, 29.4),
            ("(breite - 2*wall) / 3", true, 12.0),
            ("высота/wall", true, 7.5),
            ("360/n_2", false, 60.0),
            ("-wall", true, -2.0),
            ("2 cm - wall", true, 18.0),
        ] {
            let sum = read(text, length, &known);
            assert!(sum.value.is_some_and(|v| (v - want).abs() < 1e-9), "{text}: {sum:?}");
            assert!(!sum.names.is_empty() && sum.unknown.is_none());
        }
        let sum = read("wall + wal", true, &known);
        assert_eq!((sum.value, sum.unknown.as_deref(), sum.names.len()), (None, Some("wal"), 2));
        for text in ["2wall", "wall 2", "wall*", "wall wall", "mm", "1/(wall-2)"] {
            assert_eq!(read(text, true, &known).value, None, "{text}");
        }
        assert!(read("12+3", true, &known).names.is_empty());
    }

    #[test]
    fn a_name_is_replaced_only_where_it_stands_alone() {
        assert_eq!(replace("wall*2 + wall_2 + (Wall)", "wall", "rim"), "rim*2 + wall_2 + (rim)");
        assert_eq!(replace("30° + lean*2", "lean", "tilt"), "30° + tilt*2");
        assert_eq!(replace("1in + in_2", "in", "x"), "1in + in_2");
        assert_eq!(replace("высота-стенка", "стенка", "(0.5)"), "высота-(0.5)");
        assert!(["wall", "Höhe", "ширина_2", "_a"].iter().all(|n| is_name(n)));
        assert!(["", "2a", "a b", "mm", "In", "мм", "x", "deg", "a-b", "a*"].iter().all(|n| !is_name(n)));
    }
}
