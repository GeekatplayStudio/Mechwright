//! Tolerance stack: sizes that add up to a gap, each with what it can be off
//! by, and what is left of the gap at worst and as a rule.

use crate::{KernelError, Result};

/// One size in the chain. It counts with its sign: what opens the gap is
/// above 0, what fills it below.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Link {
    #[serde(default)]
    pub name: String,
    pub size: f64,
    /// How much larger and how much smaller the size can come out, mm. Both
    /// are above 0 and are about the size itself, not about the gap.
    pub plus: f64,
    pub minus: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// There is a gap even when everything is off the wrong way.
    Always,
    /// There is one as a rule; a rare set of parts will not fit.
    Mostly,
    /// More than one or two sets in a thousand will not fit.
    Often,
    /// There is no gap as drawn.
    Never,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stack {
    /// As drawn.
    pub gap: f64,
    pub worst: [f64; 2],
    /// By root-sum-square: about 997 of 1000 sets, when the sizes are off
    /// independently of each other and their limits are three standard
    /// deviations.
    pub likely: [f64; 2],
    pub verdict: Verdict,
    /// The share of sets that miss the gap that is wanted, by the same rule;
    /// none when it is nothing or does not follow a spread.
    pub fails: Option<f64>,
    /// The size that adds most to the spread.
    pub widest: usize,
}

/// What a printed size is off by, mm each way. An estimate from common
/// practice, not from a standard: half the width of a line for the first
/// 100 mm, and 0.2 % of the size beyond that.
pub fn printed(nozzle: f64, size: f64) -> f64 {
    let v = nozzle.clamp(0.1, 2.0) / 2.0 + (size.abs() - 100.0).max(0.0) * 0.002;
    (v * 100.0).round() / 100.0
}

/// Add up the chain. `least` is the smallest gap that is still wanted.
pub fn add_up(links: &[Link], least: f64) -> Result<Stack> {
    let bad = |text: &str| Err(KernelError::InvalidDimension(text.into()));
    if links.len() < 2 {
        return bad("a chain needs at least two sizes");
    }
    if links.iter().any(|l| ![l.size, l.plus, l.minus].iter().all(|v| v.is_finite())) || !least.is_finite() {
        return bad("every size must be a number");
    }
    if links.iter().any(|l| l.plus < 0.0 || l.minus < 0.0) {
        return bad("plus and minus are amounts: they cannot be below 0");
    }
    let gap: f64 = links.iter().map(|l| l.size).sum();
    // What fills the gap closes it by coming out larger.
    let ways = links.iter().map(|l| if l.size < 0.0 { (l.minus, l.plus) } else { (l.plus, l.minus) });
    let (more, less) = ways.clone().fold((0.0, 0.0), |s, w| (s.0 + w.0, s.1 + w.1));
    // Limits that are not the same both ways also move the middle.
    let middle = gap + ways.clone().map(|w| (w.0 - w.1) / 2.0).sum::<f64>();
    let spread = ways.map(|w| ((w.0 + w.1) / 2.0).powi(2)).sum::<f64>().sqrt();
    let (worst, likely) = ([gap - less, gap + more], [middle - spread, middle + spread]);
    let enough = |v: f64| v >= least - 1e-9;
    let verdict = if enough(worst[0]) { Verdict::Always } else if !enough(gap) { Verdict::Never } else if enough(likely[0]) { Verdict::Mostly } else { Verdict::Often };
    let widest = (0..links.len()).max_by(|a, b| (links[*a].plus + links[*a].minus).total_cmp(&(links[*b].plus + links[*b].minus)).then(b.cmp(a))).unwrap_or(0);
    let fails = (verdict == Verdict::Often && spread > 0.0).then(|| below((least - middle) / (spread / 3.0)));
    Ok(Stack { gap, worst, likely, verdict, fails, widest })
}

/// The share of a normal spread that lies below `z` standard deviations.
fn below(z: f64) -> f64 {
    // Abramowitz and Stegun 26.2.17, right to seven digits.
    let t = 1.0 / (1.0 + 0.231_641_9 * z.abs());
    let sum = [1.330_274_429, -1.821_255_978, 1.781_477_937, -0.356_563_782, 0.319_381_530].iter().fold(0.0, |s, c| (s + c) * t);
    let tail = (-z * z / 2.0).exp() / (2.0 * std::f64::consts::PI).sqrt() * sum;
    if z < 0.0 { tail } else { 1.0 - tail }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(size: f64, plus: f64, minus: f64) -> Link {
        Link { name: String::new(), size, plus, minus }
    }

    #[test]
    fn a_shaft_with_three_things_on_it() {
        // 40 between the walls, a gear of 20, a bearing of 12 and a washer of 7.5.
        let chain = [link(40.0, 0.2, 0.2), link(-20.0, 0.2, 0.2), link(-12.0, 0.0, 0.12), link(-7.5, 0.1, 0.1)];
        let s = add_up(&chain, 0.0).unwrap();
        let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} is not {b}");
        near(s.gap, 0.5);
        near(s.worst[0], 0.0);
        near(s.worst[1], 1.12);
        // The bearing only comes out smaller: 0.06 more in the middle.
        near(s.likely[0], 0.56 - (0.04f64 + 0.04 + 0.0036 + 0.01).sqrt());
        near(s.likely[1], 0.56 + (0.04f64 + 0.04 + 0.0036 + 0.01).sqrt());
        assert_eq!((s.verdict, s.widest), (Verdict::Always, 0));
        assert_eq!(add_up(&chain, 0.2).unwrap().verdict, Verdict::Mostly);
        assert_eq!(add_up(&chain, 0.4).unwrap().verdict, Verdict::Often);
        assert_eq!(add_up(&chain, 0.6).unwrap().verdict, Verdict::Never);
        assert!(add_up(&chain[..1], 0.0).is_err());
        assert!(add_up(&[link(1.0, -0.1, 0.0), link(1.0, 0.0, 0.0)], 0.0).is_err());
    }

    #[test]
    fn how_many_sets_will_not_fit() {
        let s = add_up(&[link(40.0, 0.2, 0.2), link(-39.72, 0.2, 0.2)], 0.0).unwrap();
        assert_eq!(s.verdict, Verdict::Often);
        assert!((s.fails.unwrap() - 0.0015).abs() < 2e-4, "{:?}", s.fails);
        for (z, want) in [(0.0, 0.5), (-1.0, 0.158_655), (-3.0, 0.001_350), (1.0, 0.841_345)] {
            assert!((below(z) - want).abs() < 1e-6);
        }
    }

    #[test]
    fn printed_sizes_are_off_by_half_a_line() {
        assert_eq!(printed(0.4, 20.0), 0.2);
        assert_eq!(printed(0.6, -20.0), 0.3);
        assert_eq!(printed(0.4, 200.0), 0.4);
    }
}
