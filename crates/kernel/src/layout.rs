//! Places for rectangles on as few plates as possible: the outlines of
//! parts, with a gap between them, and a corner kept free on each plate
//! when a purge tower is to stand there.

/// What the parts are laid out on.
#[derive(Clone, Copy, Debug)]
pub struct Bed {
    pub wide: f64,
    /// None: one plate as deep as it takes.
    pub deep: Option<f64>,
    pub gap: f64,
    /// Parts may be given a quarter turn where that saves a plate.
    pub turn: bool,
    /// The square at the back on the left that stays free, 0 for none.
    pub tower: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub plate: usize,
    /// From the front left corner of the plate to that of the part.
    pub at: [f64; 2],
    pub turned: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub places: Vec<Place>,
    /// The width and depth that is used of each plate.
    pub used: Vec<[f64; 2]>,
}

const NEAR: f64 = 1e-6;

#[derive(Clone, Copy, Debug)]
struct Area {
    lo: [f64; 2],
    hi: [f64; 2],
}

impl Area {
    fn size(&self, i: usize) -> f64 {
        self.hi[i] - self.lo[i]
    }
    fn meets(&self, o: &Area) -> bool {
        (0..2).all(|i| self.lo[i] < o.hi[i] - NEAR && o.lo[i] < self.hi[i] - NEAR)
    }
    fn holds(&self, o: &Area) -> bool {
        (0..2).all(|i| self.lo[i] <= o.lo[i] + NEAR && o.hi[i] <= self.hi[i] + NEAR)
    }
}

/// Lay out rectangles of these sizes.
pub fn lay(sizes: &[[f64; 2]], bed: &Bed) -> Layout {
    // Rows are what everybody expects to see. Only when something else
    // needs fewer plates is it taken, and only then are parts turned.
    let rows = rows(sizes, bed);
    let (Some(deep), false) = (bed.deep, sizes.is_empty()) else { return rows.unwrap_or(Layout { places: Vec::new(), used: Vec::new() }) };
    let area: f64 = sizes.iter().map(|s| (s[0] + bed.gap) * (s[1] + bed.gap)).sum();
    let least = (area / ((bed.wide + bed.gap) * (deep + bed.gap) - bed.tower * bed.tower).max(1.0)).ceil().max(1.0) as usize;
    let mut best = rows;
    for turn in [false, true] {
        if turn && !bed.turn {
            break;
        }
        for order in 0..4 {
            for rule in 0..2 {
                if best.as_ref().is_some_and(|b| b.used.len() <= least) {
                    break;
                }
                let found = fill(sizes, bed, deep, turn, order, rule);
                if best.as_ref().is_none_or(|b| found.used.len() < b.used.len()) {
                    best = Some(found);
                }
            }
        }
    }
    best.unwrap_or_else(|| fill(sizes, bed, deep, false, 0, 0))
}

/// In rows, the deepest first, so that each is filled with parts of similar
/// depth. None when the tower finds no room beside them.
fn rows(sizes: &[[f64; 2]], bed: &Bed) -> Option<Layout> {
    struct Row {
        plate: usize,
        x: f64,
        y: f64,
    }
    let deep = bed.deep.unwrap_or(f64::MAX);
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    // Equal parts stand beside each other.
    order.sort_by(|a, b| sizes[*b][1].total_cmp(&sizes[*a][1]).then(sizes[*b][0].total_cmp(&sizes[*a][0])));
    let (mut rows, mut used): (Vec<Row>, Vec<[f64; 2]>) = (Vec::new(), Vec::new());
    let mut places = vec![Place { plate: 0, at: [0.0; 2], turned: false }; sizes.len()];
    for i in order {
        let size = sizes[i];
        // No part is deeper than the row it joins, for they come sorted.
        let row = rows.iter().position(|r| r.x + size[0] <= bed.wide + NEAR).unwrap_or_else(|| {
            let below = |u: &[f64; 2]| if u[1] > 0.0 { u[1] + bed.gap } else { 0.0 };
            let plate = used.iter().position(|u| below(u) + size[1] <= deep + NEAR).unwrap_or_else(|| {
                used.push([0.0; 2]);
                used.len() - 1
            });
            let y = below(&used[plate]);
            used[plate][1] = y + size[1];
            rows.push(Row { plate, x: 0.0, y });
            rows.len() - 1
        });
        let row = &mut rows[row];
        places[i] = Place { plate: row.plate, at: [row.x, row.y], turned: false };
        used[row.plate][0] = used[row.plate][0].max(row.x + size[0]);
        row.x += size[0] + bed.gap;
    }
    middle(sizes, bed, places, used)
}

/// Move what stands on each plate to its middle, or as near to it as the
/// tower allows.
fn middle(sizes: &[[f64; 2]], bed: &Bed, mut places: Vec<Place>, used: Vec<[f64; 2]>) -> Option<Layout> {
    let Some(deep) = bed.deep else { return Some(Layout { places, used }) };
    for (plate, used) in used.iter().enumerate() {
        let own: Vec<usize> = (0..places.len()).filter(|i| places[*i].plate == plate).collect();
        let free = [bed.wide - used[0], deep - used[1]];
        let tower = Area { lo: [-bed.gap, deep - bed.tower - bed.gap], hi: [bed.tower + bed.gap, deep + bed.gap] };
        let clear = |by: [f64; 2]| {
            bed.tower <= 0.0 || own.iter().all(|i| {
                let (p, s) = (places[*i], sizes[*i]);
                let s = if p.turned { [s[1], s[0]] } else { s };
                let lo = [p.at[0] + by[0], p.at[1] + by[1]];
                !tower.meets(&Area { lo, hi: [lo[0] + s[0], lo[1] + s[1]] })
            })
        };
        let half = [free[0] / 2.0, free[1] / 2.0];
        // From the middle to the right, to the front, and to both.
        const STEPS: usize = 20;
        let to_right = |t: f64| half[0] + t * half[0].max(0.0);
        let to_front = |t: f64| half[1] - t * half[1].max(0.0);
        let by = (0..=STEPS).flat_map(|k| {
            let t = k as f64 / STEPS as f64;
            [[to_right(t), half[1]], [half[0], to_front(t)], [to_right(t), to_front(t)]]
        }).chain([[0.0, 0.0]]).find(|by| clear(*by))?;
        for i in own {
            places[i].at = [places[i].at[0] + by[0], places[i].at[1] + by[1]];
        }
    }
    Some(Layout { places, used })
}

/// Each part goes into the free rectangle it fits best, wherever that is.
fn fill(sizes: &[[f64; 2]], bed: &Bed, deep: f64, turn: bool, order: usize, rule: usize) -> Layout {
    let key = |s: &[f64; 2]| match order {
        0 => s[0] * s[1],
        1 => s[0].max(s[1]),
        2 => s[1],
        _ => s[0] + s[1],
    };
    let mut all: Vec<usize> = (0..sizes.len()).collect();
    all.sort_by(|a, b| key(&sizes[*b]).total_cmp(&key(&sizes[*a])));
    // Every part carries its gap behind and beside it, and so does the bed.
    let whole = Area { lo: [0.0; 2], hi: [bed.wide + bed.gap, deep + bed.gap] };
    let empty = || {
        let mut free = vec![whole];
        if bed.tower > 0.0 {
            take(&mut free, &Area { lo: [0.0, deep - bed.tower - bed.gap], hi: [bed.tower + bed.gap, deep + bed.gap] });
        }
        free
    };
    let mut plates: Vec<Vec<Area>> = Vec::new();
    let mut places = vec![Place { plate: 0, at: [0.0; 2], turned: false }; sizes.len()];
    for i in all {
        let ways: Vec<(bool, [f64; 2])> = if turn { vec![(false, sizes[i]), (true, [sizes[i][1], sizes[i][0]])] } else { vec![(false, sizes[i])] };
        let fit = |free: &[Area]| {
            let mut best: Option<([f64; 2], [f64; 2], bool, [f64; 2])> = None;
            for a in free {
                for (turned, s) in &ways {
                    let s = [s[0] + bed.gap, s[1] + bed.gap];
                    let left = [a.size(0) - s[0], a.size(1) - s[1]];
                    if left[0] < -NEAR || left[1] < -NEAR {
                        continue;
                    }
                    let score = if rule == 0 { [left[0].min(left[1]), left[0].max(left[1])] } else { [a.lo[1] + s[1], a.lo[0]] };
                    if best.as_ref().is_none_or(|b| score < b.0) {
                        best = Some((score, a.lo, *turned, s));
                    }
                }
            }
            best
        };
        let found = plates.iter().enumerate().find_map(|(p, free)| fit(free).map(|f| (p, f)));
        let (plate, (_, at, turned, s)) = found.unwrap_or_else(|| {
            plates.push(empty());
            let p = plates.len() - 1;
            // What is larger than the plate gets one to itself.
            let alone = || {
                let (turned, s) = ways[0];
                ([0.0; 2], [0.0; 2], turned, s.map(|v| v + bed.gap))
            };
            (p, fit(&plates[p]).unwrap_or_else(alone))
        });
        places[i] = Place { plate, at, turned };
        take(&mut plates[plate], &Area { lo: at, hi: [at[0] + s[0], at[1] + s[1]] });
    }
    // Together in the front left corner of what they use.
    let mut used = Vec::new();
    for plate in 0..plates.len() {
        let own = || (0..sizes.len()).filter(|i| places[*i].plate == plate).map(|i| {
            let s = if places[i].turned { [sizes[i][1], sizes[i][0]] } else { sizes[i] };
            (places[i].at, [places[i].at[0] + s[0], places[i].at[1] + s[1]])
        });
        used.push([0, 1].map(|k| own().map(|a| a.1[k]).fold(0.0, f64::max)));
    }
    middle(sizes, bed, places.clone(), used.clone()).unwrap_or(Layout { places, used })
}

/// Cut a taken area out of the free ones, and keep only the largest.
fn take(free: &mut Vec<Area>, a: &Area) {
    let mut next = Vec::new();
    for f in free.drain(..) {
        if !f.meets(a) {
            next.push(f);
            continue;
        }
        for i in 0..2 {
            if a.lo[i] > f.lo[i] + NEAR {
                let mut part = f;
                part.hi[i] = a.lo[i];
                next.push(part);
            }
            if a.hi[i] < f.hi[i] - NEAR {
                let mut part = f;
                part.lo[i] = a.hi[i];
                next.push(part);
            }
        }
    }
    for (i, f) in next.iter().enumerate() {
        let inside = next.iter().enumerate().any(|(j, o)| i != j && o.holds(f) && (!f.holds(o) || j < i));
        if !inside {
            free.push(*f);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nothing overlaps, stands over the edge or in the tower.
    fn sound(sizes: &[[f64; 2]], bed: &Bed, l: &Layout) {
        let deep = bed.deep.unwrap();
        let areas: Vec<(usize, Area)> = sizes.iter().zip(&l.places).map(|(s, p)| {
            let s = if p.turned { [s[1], s[0]] } else { *s };
            (p.plate, Area { lo: p.at, hi: [p.at[0] + s[0], p.at[1] + s[1]] })
        }).collect();
        let bedded = Area { lo: [0.0; 2], hi: [bed.wide, deep] };
        for (i, (plate, a)) in areas.iter().enumerate() {
            assert!(bedded.holds(a), "{a:?} is over the edge");
            let wide = Area { lo: a.lo.map(|v| v - bed.gap), hi: a.hi.map(|v| v + bed.gap) };
            assert!(areas[..i].iter().all(|(p, b)| p != plate || !wide.meets(b)), "{a:?} is too close to another");
            if bed.tower > 0.0 {
                assert!(!wide.meets(&Area { lo: [0.0, deep - bed.tower], hi: [bed.tower, deep] }), "{a:?} stands in the tower");
            }
        }
    }

    #[test]
    fn turning_saves_a_plate_and_is_done_only_then() {
        let bed = Bed { wide: 100.0, deep: Some(100.0), gap: 5.0, turn: false, tower: 0.0 };
        // Two wide ones and a deep one: the deep one has to lie down.
        let sizes = [[95.0, 30.0], [95.0, 30.0], [30.0, 95.0]];
        let plain = lay(&sizes, &bed);
        assert_eq!(plain.used.len(), 2);
        sound(&sizes, &bed, &plain);
        let turned = lay(&sizes, &Bed { turn: true, ..bed });
        assert_eq!((turned.used.len(), turned.places.iter().filter(|p| p.turned).count()), (1, 1));
        sound(&sizes, &bed, &turned);
        // Nothing to win: nothing is turned.
        let few = lay(&sizes[1..2], &Bed { turn: true, ..bed });
        assert_eq!(few.places, [Place { plate: 0, at: [2.5, 35.0], turned: false }]);
    }

    #[test]
    fn a_corner_stays_free_for_the_tower() {
        let bed = Bed { wide: 200.0, deep: Some(200.0), gap: 5.0, turn: true, tower: 50.0 };
        // Small ones stand in the middle as ever.
        let one = lay(&[[40.0, 40.0]], &bed);
        assert_eq!(one.places[0].at, [80.0, 80.0]);
        // A large one gives way.
        let large = [[160.0, 140.0]];
        let l = lay(&large, &bed);
        sound(&large, &bed, &l);
        assert_eq!(l.used.len(), 1);
        let many = vec![[45.0, 45.0]; 20];
        let l = lay(&many, &bed);
        sound(&many, &bed, &l);
        assert_eq!(l.used.len(), 2);
    }

    #[test]
    fn many_mixed_parts_lie_apart_on_few_plates() {
        let mut seed = 7_u64;
        let mut next = |from: f64, to: f64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            from + (to - from) * ((seed >> 33) as f64 / (1_u64 << 31) as f64)
        };
        let (mut before, mut after) = (0, 0);
        for round in 0..60 {
            let count = 3 + round % 40;
            let sizes: Vec<[f64; 2]> = (0..count).map(|_| [next(8.0, 120.0), next(8.0, 90.0)]).collect();
            let bed = Bed { wide: 210.0, deep: Some(210.0), gap: 5.0, turn: true, tower: if round % 2 == 0 { 0.0 } else { 48.0 } };
            let l = lay(&sizes, &bed);
            sound(&sizes, &bed, &l);
            before += rows(&sizes, &Bed { tower: 0.0, ..bed }).unwrap().used.len();
            after += l.used.len();
        }
        // Even with room for the tower on every second it takes fewer.
        assert!(after < before, "{after} plates, {before} in rows");
        let lots: Vec<[f64; 2]> = (0..400).map(|_| [next(5.0, 60.0), next(5.0, 60.0)]).collect();
        let started = std::time::Instant::now();
        sound(&lots, &Bed { wide: 210.0, deep: Some(210.0), gap: 3.0, turn: true, tower: 0.0 }, &lay(&lots, &Bed { wide: 210.0, deep: Some(210.0), gap: 3.0, turn: true, tower: 0.0 }));
        assert!(started.elapsed().as_secs() < 10);
    }
}
