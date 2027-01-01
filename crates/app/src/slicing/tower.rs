//! The purge tower: how large a slicer will make it, and where on the plate
//! there is room for it. The slicers leave it where it was last, or where
//! their presets have it, and do not look whether it fits there.

use gp_kernel::export::Finish;
use serde_json::{Map, Value};

use super::Job;
use super::presets::words;

/// What the settings of a print say about its tower.
#[derive(Clone, Copy, Debug)]
pub struct Tower {
    /// The width that is set, mm.
    width: f64,
    /// It is a square with ribs across its corners, as wide as it has to be.
    ribs: Option<f64>,
    /// It may have a set width as well: the settings do not say.
    either: bool,
    /// What one change of filament leaves in it, mm³.
    volume: f64,
    layer: f64,
    brim: f64,
    /// A cone around it that keeps a high one from falling, by its angle at
    /// the top, degrees.
    cone: f64,
}

/// The tower of Bambu Studio's printers, for when no slicer is asked yet.
pub const USUAL: Tower = Tower { width: 35.0, ribs: Some(8.0), either: false, volume: 60.0, layer: 0.2, brim: 3.0, cone: 0.0 };

/// The height of a print and how deep its tower has to be to stand, mm.
const STANDS: [[f64; 2]; 5] = [[0.0, 5.0], [5.0, 5.0], [100.0, 20.0], [250.0, 40.0], [350.0, 60.0]];

/// How far the tower is from the edges of the plate and from the parts, mm:
/// as it is best, and then as it will do.
const ROOM: [[f64; 2]; 5] = [[12.0, 20.0], [12.0, 10.0], [12.0, 5.0], [4.0, 5.0], [2.0, 3.0]];

impl Tower {
    /// From the settings of Bambu Studio and the programs grown from it.
    pub fn of(all: &Map<String, Value>) -> Self {
        let numbers = |key: &str| all.get(key).map(words).unwrap_or_default().iter().filter_map(|w| w.trim().parse::<f64>().ok()).collect::<Vec<_>>();
        let number = |key: &str| numbers(key).first().copied();
        let most = |keys: &[&str]| keys.iter().flat_map(|k| numbers(k)).fold(0.0, f64::max);
        let wall = all.get("wipe_tower_wall_type").map(words).unwrap_or_default();
        let either = wall.is_empty() && !all.contains_key("prime_tower_rib_wall");
        let ribs = either || number("prime_tower_rib_wall") == Some(1.0) || wall.iter().any(|w| w == "rib");
        // A printer with nowhere else to purge to does all of it there.
        let here = ["purge_in_prime_tower", "single_extruder_multi_material"].iter().all(|k| number(k) == Some(1.0));
        let volume = most(&["filament_prime_volume", "filament_prime_volume_nc", "prime_volume"]).max(if here { most(&["flush_volumes_matrix"]) } else { 0.0 });
        Self {
            width: number("prime_tower_width").filter(|w| *w > 0.0).unwrap_or(60.0),
            ribs: ribs.then(|| most(&["prime_tower_rib_width", "wipe_tower_rib_width"]).max(8.0)),
            either,
            volume: if volume > 0.0 { volume } else { 45.0 },
            layer: number("layer_height").filter(|h| *h > 0.0).unwrap_or(0.2),
            // Less than nothing leaves it to the program.
            brim: number("prime_tower_brim_width").map_or(3.0, |b| if b < 0.0 { 8.0 } else { b }),
            cone: 0.0,
        }
    }

    /// From the settings of PrusaSlicer.
    pub fn of_prusa(number: impl Fn(&str) -> Option<f64>) -> Self {
        Self {
            width: number("wipe_tower_width").filter(|w| *w > 0.0).unwrap_or(60.0),
            ribs: None,
            either: false,
            // With one nozzle for all it also rams the old filament out.
            volume: if number("single_extruder_multi_material") == Some(1.0) { number("multimaterial_purging").unwrap_or(140.0) * 1.3 + 50.0 } else { 60.0 },
            layer: number("layer_height").filter(|h| *h > 0.0).unwrap_or(0.2),
            brim: number("wipe_tower_brim_width").unwrap_or(2.0).max(0.0),
            cone: number("wipe_tower_cone_angle").unwrap_or(0.0).clamp(0.0, 90.0),
        }
    }

    /// Its width and depth with the brim, for so many filaments and a print
    /// so high. Rather a little too large than too small.
    pub fn size(&self, filaments: usize, height: f64) -> [f64; 2] {
        let area = self.volume * filaments.max(2).saturating_sub(1) as f64 / self.layer;
        let stands = STANDS.windows(2).find(|w| height <= w[1][0]).map_or(STANDS[4][1], |w| w[0][1] + (w[1][1] - w[0][1]) * (height - w[0][0]).max(0.0) / (w[1][0] - w[0][0]));
        let around = 2.0 * self.brim;
        match self.ribs {
            // Ribs reach over the corners, and the walls take their part.
            Some(rib) => [(area.sqrt().max(stands) * 1.2 + rib).max(if self.either { self.width } else { 0.0 }) + around; 2],
            None => [self.width + around, (area / self.width).max(stands) * 1.1 + 1.0 + around],
        }
    }

    /// How much further than its walls and the brim it reaches on each side.
    fn beyond(&self, filaments: usize, height: f64) -> [f64; 2] {
        let wide = 2.0 * height * (self.cone / 2.0).to_radians().tan() + 2.0 * self.brim;
        self.size(filaments, height).map(|s| ((wide - s) / 2.0).max(0.0))
    }

    /// The side of the corner to keep free for it when parts are laid out.
    pub fn corner(&self, filaments: usize, height: f64) -> f64 {
        let [edge, gap] = ROOM[3];
        self.size(filaments, height).into_iter().fold(0.0, f64::max) + edge + gap
    }
}

/// Where the towers go.
#[derive(Debug, Default, PartialEq)]
pub struct Places {
    /// The corner of the tower of each plate that is printed on, without the
    /// brim, from the corner of the plate.
    pub at: Vec<[f64; 2]>,
    /// The plates that have no room for it, from 0.
    pub crowded: Vec<usize>,
}

impl Places {
    /// As the settings have them, a list for each axis.
    pub fn words(&self, axis: usize) -> Vec<String> {
        self.at.iter().map(|p| format!("{:.2}", p[axis])).collect()
    }
}

/// How fine the plate is looked at, mm.
const CELL: f64 = 2.0;

/// A plate in squares: those that something stands on.
struct Field {
    wide: usize,
    deep: usize,
    taken: Vec<bool>,
}

impl Field {
    fn new(size: [f64; 2]) -> Self {
        let [wide, deep] = size.map(|s| (s / CELL).floor().max(1.0) as usize);
        Self { wide, deep, taken: vec![false; wide * deep] }
    }

    /// Take all squares a triangle touches.
    fn triangle(&mut self, mut t: [[f64; 2]; 3]) {
        let turn = (t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[1][1] - t[0][1]) * (t[2][0] - t[0][0]);
        // One that stands upright has its edges in others that do not.
        if turn.abs() < 1e-9 {
            return;
        }
        if turn < 0.0 {
            t.swap(1, 2);
        }
        let span = |i: usize, n: usize| {
            let (lo, hi) = t.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[i]), b.max(p[i])));
            ((lo / CELL).floor().max(0.0) as usize, ((hi / CELL).floor() + 1.0).clamp(0.0, n as f64) as usize)
        };
        let ((x0, x1), (y0, y1)) = (span(0, self.wide), span(1, self.deep));
        for y in y0..y1 {
            for x in x0..x1 {
                let c = [(x as f64 + 0.5) * CELL, (y as f64 + 0.5) * CELL];
                // Left of every edge, or not further right of it than the
                // square is wide that way.
                let touches = (0..3).all(|i| {
                    let (a, b) = (t[i], t[(i + 1) % 3]);
                    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                    dx * (c[1] - a[1]) - dy * (c[0] - a[0]) >= -(dx.abs() + dy.abs()) * CELL / 2.0
                });
                if touches {
                    self.taken[y * self.wide + x] = true;
                }
            }
        }
    }

    fn rect(&mut self, lo: [f64; 2], hi: [f64; 2]) {
        self.triangle([lo, [hi[0], lo[1]], hi]);
        self.triangle([lo, hi, [lo[0], hi[1]]]);
    }

    /// How many squares are taken left of and below each corner.
    fn sums(&self) -> Vec<u32> {
        let row = self.wide + 1;
        let mut sums = vec![0; row * (self.deep + 1)];
        for y in 0..self.deep {
            for x in 0..self.wide {
                sums[(y + 1) * row + x + 1] = sums[y * row + x + 1] + sums[(y + 1) * row + x] - sums[y * row + x] + u32::from(self.taken[y * self.wide + x]);
            }
        }
        sums
    }

    /// A free place for something of this size, as near to a corner as there
    /// is, the back left one if there is a choice. Without one, where it
    /// stands on the least, and `false`.
    fn place(&self, size: [f64; 2]) -> ([f64; 2], bool) {
        let sums = self.sums();
        let plate = [self.wide, self.deep];
        let taken = |lo: [f64; 2], hi: [f64; 2]| {
            let at = |v: f64, n: usize, up: bool| (if up { (v / CELL).ceil() } else { (v / CELL).floor() }).clamp(0.0, n as f64) as usize;
            let (x0, y0, x1, y1) = (at(lo[0], plate[0], false), at(lo[1], plate[1], false), at(hi[0], plate[0], true), at(hi[1], plate[1], true));
            let row = plate[0] + 1;
            sums[y1 * row + x1] + sums[y0 * row + x0] - sums[y0 * row + x1] - sums[y1 * row + x0]
        };
        let whole = plate.map(|n| n as f64 * CELL);
        // Every place on a grid that begins and ends at the edge.
        let steps = |i: usize, edge: f64| -> Vec<f64> {
            let (from, to) = (edge, whole[i] - edge - size[i]);
            if to < from {
                return Vec::new();
            }
            let n = ((to - from) / CELL).ceil() as usize;
            (0..=n).map(|k| (from + k as f64 * CELL).min(to)).collect()
        };
        let mut least: Option<(u32, f64, [f64; 2])> = None;
        for [edge, gap] in ROOM {
            let (xs, ys) = (steps(0, edge), steps(1, edge));
            let (Some(x1), Some(y1)) = (xs.last().copied(), ys.last().copied()) else { continue };
            let mut best: Option<(f64, [f64; 2])> = None;
            for &y in &ys {
                for &x in &xs {
                    // The corners in the order they are liked.
                    let far = [[edge, y1], [x1, y1], [edge, edge], [x1, edge]].iter().enumerate().map(|(i, c)| (x - c[0]).hypot(y - c[1]) + i as f64 * 0.01).fold(f64::MAX, f64::min);
                    let on = taken([x - gap, y - gap], [x + size[0] + gap, y + size[1] + gap]);
                    if on == 0 && best.is_none_or(|b| far < b.0) {
                        best = Some((far, [x, y]));
                    }
                    if least.is_none_or(|l| (on, far) < (l.0, l.1)) {
                        least = Some((on, far, [x, y]));
                    }
                }
            }
            if let Some((_, at)) = best {
                return (at, true);
            }
        }
        (least.map_or([0.0; 2], |l| l.2), false)
    }
}

/// Where the middle of a plate is in the design. Parts that stand on the
/// plate as it is drawn stay where they are: it is the layout that leaves
/// room for the tower. When there is only one plate and the parts are not on
/// it, they are put in its middle.
pub fn middle(job: &Job, on: &[usize], plate: usize, size: [f64; 2]) -> [f64; 2] {
    const EDGE: f64 = 2.0;
    if !on.is_empty() {
        return [job.plates.map_or(0.0, |p| p.middle(plate)), 0.0];
    }
    let r = job.parts.iter().flat_map(|p| &p.1.positions).fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |r, p| [r[0].min(p[0]), r[1].min(p[1]), r[2].max(p[0]), r[3].max(p[1])]);
    let stands = (0..2).all(|i| r[i] >= EDGE - size[i] / 2.0 && r[i + 2] <= size[i] / 2.0 - EDGE);
    if r[2] < r[0] || stands { [0.0; 2] } else { [(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0] }
}

/// Where the tower goes on each plate. `bed` is the corner and the size of
/// the plate, `shut` are parts of it where no tower may stand.
pub fn places(job: &Job, [least, size]: [[f64; 2]; 2], tower: &Tower, shut: &[[[f64; 2]; 2]]) -> Places {
    let on = job.on();
    let mut plates: Vec<usize> = if on.is_empty() { vec![0] } else { on.clone() };
    plates.sort_unstable();
    plates.dedup();
    let mut out = Places::default();
    for plate in plates {
        let own: Vec<usize> = (0..job.parts.len()).filter(|i| on.is_empty() || on[*i] == plate).collect();
        let from = middle(job, &on, plate, size);
        let mut field = Field::new(size);
        for [lo, hi] in shut {
            field.rect([lo[0] - least[0], lo[1] - least[1]], [hi[0] - least[0], hi[1] - least[1]]);
        }
        let (mut low, mut high) = (f64::MAX, f64::MIN);
        for i in &own {
            let mesh = job.parts[*i].1;
            for p in &mesh.positions {
                (low, high) = (low.min(p[2]), high.max(p[2]));
            }
            for t in &mesh.tris {
                field.triangle(t.map(|v| {
                    let p = mesh.positions[v as usize];
                    [p[0] - from[0] + size[0] / 2.0, p[1] - from[1] + size[1] / 2.0]
                }));
            }
        }
        let (parts, finishes): (Vec<_>, Vec<_>) = own.iter().map(|i| (job.parts[*i].clone(), job.finishes.get(*i).cloned().unwrap_or_else(|| Finish::new(Finish::GREY, None)))).unzip();
        let filaments = gp_kernel::export::filaments(&parts, &finishes).len();
        let height = (high - low).max(0.0);
        let (size, beyond) = (tower.size(filaments, height), tower.beyond(filaments, height));
        let (at, fits) = field.place([size[0] + 2.0 * beyond[0], size[1] + 2.0 * beyond[1]]);
        // One filament needs no tower, wherever it is put.
        if !fits && filaments > 1 {
            out.crowded.push(plate);
        }
        out.at.push([0, 1].map(|i| at[i] + beyond[i] + tower.brim));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::slicing::tests::cube;
    use gp_kernel::export::Finish;
    use gp_kernel::scene::Plates;
    use serde_json::json;

    const PLATE: [[f64; 2]; 2] = [[0.0, 0.0], [256.0, 256.0]];

    fn settings() -> Tower {
        Tower::of(json!({"prime_tower_rib_wall": "1", "prime_tower_rib_width": "8", "prime_tower_width": "60", "prime_tower_brim_width": "3", "layer_height": "0.2", "filament_prime_volume": ["30", "30"], "filament_prime_volume_nc": ["60", "60"]}).as_object().unwrap())
    }

    /// What Bambu Studio 2 made of plates of boxes: filaments, height and the
    /// width and depth of the tower with its brim, taken from the G-code.
    #[test]
    fn the_size_covers_what_bambu_studio_prints() {
        for (n, height, wide, deep) in [(2, 20.0, 32.8, 28.0), (2, 100.0, 32.8, 28.0), (2, 240.0, 53.3, 43.2), (4, 20.0, 48.2, 41.4), (6, 20.0, 58.9, 55.1), (6, 100.0, 58.9, 55.1)] {
            let size = settings().size(n, height);
            assert!(size[0] >= wide && size[1] >= deep && size[0] < wide + 8.0, "{n} filaments, {height} mm: {size:?}");
        }
        assert!(USUAL.corner(2, 20.0) < 53.0 && USUAL.corner(6, 20.0) > 64.0);
        // OrcaSlicer's for a Creality K1C, whose presets do not name the wall.
        let orca = Tower::of(json!({"prime_tower_width": "35", "prime_volume": "45"}).as_object().unwrap());
        for (n, side) in [(2, 26.0_f64), (4, 38.4), (6, 46.0)] {
            assert!(orca.size(n, 20.0)[0] >= side.max(41.0) && orca.size(n, 20.0)[0] < side + 16.0);
        }
        // PrusaSlicer's for an MK4S with a filament changer.
        let prusa = Tower::of_prusa(|key| Some(match key {
            "wipe_tower_width" => 60.0,
            "multimaterial_purging" => 80.0,
            "single_extruder_multi_material" => 1.0,
            "wipe_tower_cone_angle" => 25.0,
            "layer_height" => 0.2,
            _ => 2.0,
        }));
        for (n, deep) in [(2, 15.1), (4, 39.9)] {
            let size = prusa.size(n, 20.0);
            assert!(size[0] >= 63.6 && size[1] >= deep && size[1] < deep + 8.0, "{n} filaments: {size:?}");
        }
        assert_eq!(prusa.beyond(2, 20.0), [0.0, 0.0]);
        assert!(prusa.beyond(2, 150.0)[1] > 15.0);
        // A tower of a set width grows in depth.
        let plain = Tower::of(json!({"prime_tower_width": "35", "prime_volume": "45", "wipe_tower_wall_type": "rectangle"}).as_object().unwrap());
        assert_eq!(plain.size(3, 10.0)[0], 41.0);
        assert!(plain.size(9, 10.0)[1] > plain.size(3, 10.0)[1]);
    }

    fn slab(x: [f64; 2], y: [f64; 2]) -> gp_kernel::TriMesh {
        let mut m = cube(0.0);
        for p in &mut m.positions {
            *p = [if p[0] > 0.0 { x[1] } else { x[0] }, if p[1] > 0.0 { y[1] } else { y[0] }, p[2]];
        }
        m
    }

    fn colours(n: u8) -> Vec<Finish> {
        (0..n).map(|i| Finish::new([i, 0, 0], None)).collect()
    }

    #[test]
    fn it_stands_on_the_plate_and_clear_of_the_parts() {
        let six: Vec<_> = (0..6).map(|i| cube(f64::from(i) * 20.0 - 50.0)).collect();
        let parts: Vec<_> = six.iter().map(|m| ("box".to_string(), m)).collect();
        let job = Job { parts: &parts, finishes: &colours(6), plates: None };
        let found = places(&job, PLATE, &settings(), &[]);
        assert!(found.crowded.is_empty());
        let [x, y] = found.at[0];
        let size = settings().size(6, 5.0);
        assert!(x < 20.0 && y > 150.0 && y - 3.0 + size[1] <= 256.0, "not at the back on the left: {x} {y}");
        // Where the corner at the back is shut it takes another.
        let found = places(&job, PLATE, &settings(), &[[[0.0, 200.0], [256.0, 256.0]]]);
        assert!(found.crowded.is_empty() && found.at[0][1] - 3.0 + size[1] <= 200.0);
    }

    #[test]
    fn a_gap_between_parts_is_found_and_a_full_plate_is_said() {
        // A frame with a large opening a little off its middle.
        let sides = [slab([-120.0, 120.0], [-120.0, -60.0]), slab([-120.0, 120.0], [30.0, 120.0]), slab([-120.0, -50.0], [-120.0, 120.0]), slab([40.0, 120.0], [-120.0, 120.0])];
        let parts: Vec<_> = sides.iter().map(|m| ("side".to_string(), m)).collect();
        let two = [Finish::new([1, 0, 0], None), Finish::new([2, 0, 0], None), Finish::new([1, 0, 0], None), Finish::new([1, 0, 0], None)];
        let job = Job { parts: &parts, finishes: &two, plates: None };
        let found = places(&job, PLATE, &settings(), &[]);
        assert!(found.crowded.is_empty());
        let size = settings().size(2, 5.0);
        let [x, y] = found.at[0].map(|v| v - 3.0 - 128.0);
        assert!(x >= -47.0 && x + size[0] <= 37.0 && y >= -57.0 && y + size[1] <= 27.0, "{x} {y}");

        let all = slab([-120.0, 120.0], [-120.0, 120.0]);
        let small = cube(0.0);
        let parts = [("all".to_string(), &all), ("small".to_string(), &small)];
        let full = Job { parts: &parts, finishes: &colours(2), plates: None };
        let found = places(&full, PLATE, &settings(), &[]);
        assert_eq!(found.crowded, [0]);
        assert!(found.at[0].iter().all(|v| (5.0..220.0).contains(v)), "off the plate: {:?}", found.at);
        // In one colour there is nothing to say.
        assert!(places(&Job { finishes: &[], ..full }, PLATE, &settings(), &[]).crowded.is_empty());
    }

    /// Parts on the plate are not pushed back into the corner that was left
    /// free for the tower.
    #[test]
    fn parts_on_the_plate_stay_where_they_are() {
        let on = |x: [f64; 2], y: [f64; 2]| {
            let m = slab(x, y);
            middle(&Job { parts: &[("a".to_string(), &m)], finishes: &[], plates: None }, &[], 0, [256.0, 256.0])
        };
        assert_eq!(on([-110.0, 110.0], [-120.0, 50.0]), [0.0, 0.0]);
        assert_eq!(on([10.0, 160.0], [-120.0, 50.0]), [85.0, -35.0]);
    }

    #[test]
    fn each_plate_has_its_own() {
        let (a, b, c) = (slab([-120.0, 40.0], [-120.0, 120.0]), slab([180.0, 420.0], [-120.0, 120.0]), cube(390.0));
        let parts = [("a".to_string(), &a), ("b".to_string(), &b), ("c".to_string(), &c)];
        let plates = Plates { count: 2, step: 300.0 };
        let job = Job { parts: &parts, finishes: &colours(3), plates: Some(&plates) };
        let found = places(&job, PLATE, &settings(), &[]);
        assert_eq!(found.at.len(), 2);
        assert!(found.at[0][0] > 168.0 && found.at[0][1] > 150.0, "{:?}", found.at);
        assert_eq!(found.crowded, [1]);
        assert_eq!(found.words(0)[0], format!("{:.2}", found.at[0][0]));
    }
}
