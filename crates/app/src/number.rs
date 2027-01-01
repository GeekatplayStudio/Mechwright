//! Numbers as people type them: sums, inches, a comma for the point, names of
//! variables. Every number field of the window is made here, so that it works
//! in all of them.

use std::cell::RefCell;

use eframe::egui::DragValue;
use eframe::emath::Numeric;
use gp_kernel::formula;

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

thread_local! {
    /// The variables of the project, as they are in this frame.
    static KNOWN: RefCell<Vec<(String, f64)>> = const { RefCell::new(Vec::new()) };
    /// What was typed into the last field that was left.
    static TYPED: RefCell<Option<Typed>> = const { RefCell::new(None) };
    /// A name that was typed and that nobody knows.
    static UNKNOWN: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// What was typed, when a field took it.
pub struct Typed {
    pub text: String,
    /// There are names of variables in it.
    pub named: bool,
}

/// Once a frame: the variables every number field understands.
pub fn know(all: Vec<(String, f64)>) {
    KNOWN.set(all);
}

/// What was typed since this was asked last.
pub fn typed() -> Option<Typed> {
    TYPED.take()
}

/// A name that was typed and is no variable.
pub fn unknown() -> Option<String> {
    UNKNOWN.take()
}

fn read(text: &str, length: bool) -> Option<f64> {
    let sum = KNOWN.with_borrow(|known| formula::read(text, length, &|name| known.iter().find(|k| formula::same(&k.0, name)).map(|k| k.1)));
    if sum.unknown.is_some() {
        UNKNOWN.set(sum.unknown);
    }
    sum.value.inspect(|_| TYPED.set(Some(Typed { text: text.trim().to_owned(), named: !sum.names.is_empty() })))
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
