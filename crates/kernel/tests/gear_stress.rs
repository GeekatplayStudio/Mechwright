//! Many gears at once: rows of trains of every kind in one project, matched,
//! laid out again and turned, with the time each step takes. The times are
//! printed (`--nocapture`), and bounds far above them catch a step that has
//! become slow by an order of magnitude.

use std::time::Instant;

use gp_kernel::api::Session;
use gp_kernel::text::NoFonts;
use serde_json::{Value, json};

struct Dice(u64);
impl Dice {
    fn roll(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as f64 / (1u64 << 31) as f64
    }
    fn teeth(&mut self, from: u32, to: u32) -> u32 {
        from + (self.roll() * f64::from(to - from)) as u32
    }
}

fn ok(s: &mut Session, tool: &str, args: Value) -> Value {
    s.call(tool, &args).unwrap_or_else(|e| panic!("{tool} {args}: {e}"))
}

fn id(v: &Value) -> u64 {
    v["id"].as_u64().unwrap()
}

#[test]
fn hundreds_of_gears_of_every_kind_run_together() {
    let mut s = Session::new(Box::new(NoFonts), Vec::new());
    let mut dice = Dice(7);
    let (mut made, mut matched, mut rows) = (0, 0, Vec::new());
    let start = Instant::now();
    let (mut slowest_match, mut slowest_plan) = (0.0f64, 0.0f64);
    const ROWS: usize = 26;
    for row in 0..ROWS {
        let y = row as f64 * 400.0;
        let module = [1.0, 1.5, 2.0, 2.5][row % 4];
        let kind = ["spur", "helical", "herringbone"][row % 3];
        // A row of gears dropped roughly beside each other, as by hand.
        let mut ids = Vec::new();
        let mut x = 0.0;
        let mut last_r = 0.0;
        for i in 0..10 {
            let z = dice.teeth(14, 60);
            let r = module * f64::from(z) / 2.0;
            if i > 0 {
                x += last_r + r + dice.roll() * 3.0;
            }
            last_r = r;
            let wobble = (dice.roll() - 0.5) * 8.0;
            ids.push(id(&ok(&mut s, "add_gear", json!({"kind": kind, "teeth": z, "module": module, "position": [x, y + wobble, 0], "simplified": true}))));
        }
        made += ids.len();
        // Other kinds hang on the row: a ring round nothing yet, a worm
        // across the last gear, a bevel leaning at the first, a rack.
        let extra = match row % 4 {
            0 => Some(ok(&mut s, "add_gear", json!({"kind": "rack", "teeth": 20, "module": module, "position": [0, y - 80.0, 0]}))),
            1 => Some(ok(&mut s, "add_gear", json!({"kind": "worm", "teeth": 1, "module": module, "position": [x + last_r + 12.0, y, 4], "rotation": [90, 0, 0]}))),
            2 => Some(ok(&mut s, "add_gear", json!({"kind": "bevel", "teeth": 20, "module": module, "position": [-40.0, y, 20], "rotation": [0, 90, 0]}))),
            _ => None,
        };
        let t = Instant::now();
        let report = ok(&mut s, "match_gears", json!({"ids": ids}));
        slowest_match = slowest_match.max(t.elapsed().as_secs_f64());
        if row % 5 == 0 {
            println!("row {row} ({kind}): match {:.3} s", t.elapsed().as_secs_f64());
        }
        assert_eq!(report["matched"], 9, "row {row}: {report}");
        matched += 9;
        if let Some(e) = extra {
            made += 1;
            let lead = if row % 4 == 1 { ids[9] } else { ids[0] };
            let r = ok(&mut s, "match_gears", json!({"ids": [lead, id(&e)], "change": "best"}));
            matched += r["matched"].as_u64().unwrap() as usize;
        }
        rows.push(ids);
    }
    let built = start.elapsed().as_secs_f64();

    // Every row is laid out again between its two ends, both ways round.
    let t_all = Instant::now();
    let (mut laid, mut refused) = (0, 0);
    for (row, ids) in rows.iter().enumerate() {
        // The ends of some rows became a worm wheel or a bevel gear above.
        let (first, last, between) = (ids[1], ids[8], &ids[2..8]);
        let was = (ok(&mut s, "get_part", json!({"id": last}))["position"].clone(), ok(&mut s, "get_part", json!({"id": first}))["position"].clone());
        for same in [row % 2 == 0, row % 2 != 0] {
            let t = Instant::now();
            let out = s.call("optimize_gear_train", &json!({"input": first, "output": last, "between": between, "same_direction": same}));
            slowest_plan = slowest_plan.max(t.elapsed().as_secs_f64());
            match out {
                Ok(v) => {
                    laid += 1;
                    assert_eq!(v["same_direction"], same, "row {row}");
                    let z = |id: u64, s: &mut Session| ok(s, "get_part", json!({"id": id}));
                    assert_eq!((z(last, &mut s)["position"].clone(), z(first, &mut s)["position"].clone()), was, "row {row}");
                }
                // Leaning teeth allow one direction only.
                Err(e) => {
                    refused += 1;
                    assert!(e.to_string().contains("of these two gears lean"), "row {row} same {same}: {e}");
                }
            }
        }
    }
    let planned = t_all.elapsed().as_secs_f64();

    // One step of every train: all linked joints follow.
    let t = Instant::now();
    let joints: Vec<u64> = s.doc.joints.iter().map(|j| j.id).filter(|j| !s.doc.links.iter().any(|l| l.driven == *j)).collect();
    for (i, j) in joints.iter().enumerate().take(40) {
        s.doc.drive(*j, 3.0 + i as f64);
    }
    let turned = t.elapsed().as_secs_f64();
    let t = Instant::now();
    let pairs = gp_kernel::gear_train::pairs(&s.doc);
    let listed = t.elapsed().as_secs_f64();
    let t = Instant::now();
    let fitting = pairs.iter().take(60).filter(|p| gp_kernel::gear_train::fits(&s.doc, p)).count();
    let checked = t.elapsed().as_secs_f64();

    println!("gears {made}, matched {matched}, joints {}, links {}", s.doc.joints.len(), s.doc.links.len());
    println!("build and match {built:.2} s, slowest match of ten {slowest_match:.3} s");
    println!("laid out again {laid} times, refused {refused}, in {planned:.2} s, slowest {slowest_plan:.3} s");
    println!("turning 40 trains {turned:.4} s; listing {} pairs {listed:.4} s; checking 60 pairs {checked:.3} s ({fitting} fit)", pairs.len());
    assert!(made >= 270 && matched >= 240);
    assert!(laid >= ROWS && laid + refused == 2 * ROWS, "only {laid} layouts, {refused} refused");
    assert!(slowest_match < 5.0 && slowest_plan < 10.0 && checked < 20.0);
}
