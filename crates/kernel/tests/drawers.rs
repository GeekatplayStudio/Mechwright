//! Drawers: the bins fill them without touching, walls move, bins join and
//! split, and a base reaches from edge to edge in plates that print.

use gp_kernel::api::Session;
use gp_kernel::drawers::{LEAST, Layout};
use gp_kernel::mesh::{BoolOp, Solid};
use gp_kernel::text::NoFonts;
use serde_json::{Value, json};

fn fresh() -> Session {
    Session::new(Box::new(NoFonts), Vec::new())
}

fn call(s: &mut Session, tool: &str, args: Value) -> Value {
    s.call(tool, &args).unwrap_or_else(|e| panic!("{tool} {args}: {e}"))
}

fn all(s: &Session) -> Vec<Solid> {
    s.doc.parts.iter().map(|p| gp_kernel::shape::build(&p.shape, &p.fill, &NoFonts).unwrap().transformed(&s.doc.pose(p))).collect()
}

fn apart(of: &[Solid]) -> bool {
    (0..of.len()).all(|i| (0..i).all(|j| of[i].boolean(&of[j], BoolOp::Intersect).map_or(0.0, |s| s.volume()) < 0.01))
}

fn reach(of: &[Solid]) -> [f64; 6] {
    let (lo, hi) = of.iter().map(Solid::bounds).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))).unwrap();
    [lo.x, lo.y, lo.z, hi.x, hi.y, hi.z]
}

fn full(l: &Layout) {
    l.check().unwrap();
    let area: f64 = l.bins.iter().map(|b| b[2] * b[3]).sum();
    assert!((area - l.width * l.depth).abs() < 1e-6 * area, "the drawer is not full: {l:?}");
}

#[test]
fn bins_fill_the_drawer() {
    let mut s = fresh();
    let r = call(&mut s, "add_drawer_bins", json!({"width": 402, "depth": 305, "height": 60, "columns": 3, "rows": 2, "scoop": true, "label": true}));
    assert_eq!((r["bins"].as_array().unwrap().len(), &r["sizes"], &r["too_large"]), (6, &json!(1), &json!([])));
    let solids = all(&s);
    assert!(apart(&solids));
    let at = reach(&solids);
    for (a, b) in at.iter().zip([-200.6, -152.1, 0.0, 200.6, 152.1, 60.0]) {
        assert!((a - b).abs() < 1e-3, "{at:?}");
    }
    // Laid out to print they are apart as well, and every one is on the plate.
    call(&mut s, "put_together", json!({"together": false}));
    let solids = all(&s);
    assert!(apart(&solids) && solids.iter().all(|s| s.bounds().0.z.abs() < 1e-6));
}

#[test]
fn own_bins_are_checked() {
    let mut s = fresh();
    let mut tell = |bins: Value| s.call("add_drawer_bins", &json!({"width": 300, "depth": 200, "bins": bins})).map_err(|e| e.to_string());
    let r = tell(json!([[0, 0, 100, 200], [100, 0, 200, 80]])).unwrap();
    assert_eq!(r["bins"].as_array().unwrap().len(), 2, "a place may stay empty");
    assert!(tell(json!([[0, 0, 100, 200], [90, 0, 200, 80]])).unwrap_err().contains("overlap"));
    assert!(tell(json!([[0, 0, 310, 200]])).unwrap_err().contains("out of the drawer"));
    assert!(tell(json!([[0, 0, 15, 200]])).unwrap_err().contains("smaller"));
    let r = s.call("add_drawer_bins", &json!({"width": 500, "depth": 200, "columns": 2, "rows": 1, "printer": [200, 200, 200]})).unwrap();
    assert_eq!(r["too_large"], json!([1, 2]));
}

#[test]
fn walls_move_and_the_drawer_stays_full() {
    let mut l = Layout::even(300.0, 200.0, 3, 2);
    full(&l);
    // A wall runs through where four corners meet: each bin has its own
    // stretch, so the two rows move one by one.
    assert_eq!(l.walls().len(), 4 + 3);
    let wall = l.walls().into_iter().find(|w| w.axis == 0 && w.before == [0]).unwrap();
    assert_eq!((wall.at, wall.from, wall.to), (100.0, 0.0, 100.0));
    l.slide(&wall, 130.0);
    full(&l);
    assert_eq!((l.bins[0][2], l.bins[1][2], l.bins[3][2]), (130.0, 70.0, 100.0));
    // It stops where a bin would get too small.
    let wall = l.walls().into_iter().find(|w| w.axis == 0 && w.before == [0]).unwrap();
    l.slide(&wall, 500.0);
    full(&l);
    assert_eq!(l.bins[1][2], LEAST);
    // A typed size moves the wall behind the bin, or the one before the last.
    l.resize(2, 0, 60.0);
    l.resize(5, 1, 50.0);
    full(&l);
    assert!((l.bins[2][2] - 60.0).abs() < 1e-9 && (l.bins[5][3] - 50.0).abs() < 1e-9);
}

#[test]
fn bins_join_and_split() {
    let mut l = Layout::even(300.0, 200.0, 3, 2);
    assert!(l.joined(&[0, 4]).is_none() && l.joined(&[0]).is_none() && l.joined(&[0, 2]).is_none(), "only what makes a rectangle");
    assert_eq!(l.merge(&[1, 0]), Some(0));
    full(&l);
    assert_eq!((l.bins.len(), l.bins[0]), (5, [0.0, 0.0, 200.0, 100.0]));
    assert!(l.split(0, 1));
    full(&l);
    assert_eq!((l.bins[0], l.bins[1]), ([0.0, 0.0, 200.0, 50.0], [0.0, 50.0, 200.0, 50.0]));
    assert!(l.split(1, 1) && !l.split(1, 1), "50 can be halved once, 25 cannot");
    // The wide bins and the two behind them share one wall.
    let wall = l.walls().into_iter().find(|w| w.axis == 1 && w.before == [2]).unwrap();
    assert_eq!(wall.after.len(), 2);
    let l = l.fitted(450.0, 180.0);
    full(&l);
    // Many random steps never leave a gap.
    let (mut l, mut seed) = (l, 7u64);
    let mut roll = |n: usize| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as usize % n.max(1)
    };
    for _ in 0..500 {
        let i = roll(l.bins.len());
        match roll(4) {
            0 => drop(l.split(i, roll(2))),
            1 => drop(l.merge(&[i, roll(l.bins.len())])),
            2 => l.resize(i, roll(2), roll(200) as f64),
            _ => {
                let walls = l.walls();
                if !walls.is_empty() {
                    l.slide(&walls[roll(walls.len())], roll(400) as f64);
                }
            }
        }
        full(&l);
    }
}

#[test]
fn a_base_reaches_from_edge_to_edge() {
    for (middle, magnets) in [(true, false), (false, true)] {
        let mut s = fresh();
        let r = call(&mut s, "add_drawer_base", json!({"width": 402, "depth": 305, "gap": 0.5, "middle": middle, "magnets": magnets, "printer": [220, 220, 220]}));
        assert_eq!(r["cells"], json!([9, 7]));
        let plates = r["plates_mm"].as_array().unwrap();
        assert_eq!(plates.len(), 6);
        assert!(plates.iter().all(|p| p[0].as_f64().unwrap() <= 214.0 && p[1].as_f64().unwrap() <= 214.0), "{plates:?}");
        let solids = all(&s);
        assert!(apart(&solids));
        let at = reach(&solids);
        for (a, b) in at.iter().zip([-200.5, -152.0, 0.0, 200.5, 152.0]) {
            assert!((a - b).abs() < 1e-3, "{at:?}");
        }
        // The cells of all plates are on one grid: nothing stands at the
        // middle of any of them above the floor.
        let first = [if middle { -4.0 * 42.0 } else { -200.5 + 21.0 }, if middle { -3.0 * 42.0 } else { -152.0 + 21.0 }];
        let points: Vec<[f64; 3]> = solids.iter().flat_map(|s| s.mesh().positions).collect();
        let near = |x: f64, y: f64| points.iter().filter(|p| p[2] > 4.0 && (p[0] - x).hypot(p[1] - y) < 16.0).count();
        for i in 0..9 {
            for j in 0..7 {
                assert_eq!(near(first[0] + 42.0 * f64::from(i), first[1] + 42.0 * f64::from(j)), 0, "cell {i} {j}");
            }
        }
    }
    let r = fresh().call("add_drawer_base", &json!({"width": 402, "depth": 305, "strips": false})).unwrap();
    assert_eq!(r["strips_mm"], json!([0.0, 0.0, 0.0, 0.0]));
    assert!(fresh().call("add_drawer_base", &json!({"width": 30, "depth": 305})).is_err());
}
