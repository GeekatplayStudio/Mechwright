//! How long the window takes for what is done most: a frame in which nothing
//! happens, the mouse over the parts, a mechanism that plays, another tab.
//!
//! `cargo test --release -p mechwright how_fast -- --ignored --nocapture`
//! measures; projects (.gpb) in the folder MECHWRIGHT_SPEED are added.

use std::time::Instant;

use eframe::egui::{Event, pos2};
use serde_json::json;

use crate::access::tests::Bench;

/// The middle and the longest of some times, ms.
fn said(mut times: Vec<f64>) -> String {
    times.sort_by(f64::total_cmp);
    format!("{:7.2} ({:7.2})", times[times.len() / 2], times[times.len() - 1])
}

fn frames(b: &mut Bench, count: usize, mut before: impl FnMut(&mut Bench, usize) -> Vec<Event>) -> Vec<f64> {
    (0..count)
        .map(|i| {
            let events = before(b, i);
            let began = Instant::now();
            b.frame(events);
            began.elapsed().as_secs_f64() * 1000.0
        })
        .collect()
}

fn measure(name: &str, b: &mut Bench) {
    b.settle();
    let still = said(frames(b, 30, |_, _| Vec::new()));
    let over = said(frames(b, 60, |_, i| vec![Event::PointerMoved(pos2(300.0 + 11.0 * i as f32, 500.0 + 5.0 * (i % 9) as f32))]));
    b.frame(vec![Event::PointerGone]);
    let lead = b.app.doc.links.first().map(|l| l.driver).or_else(|| b.app.doc.joints.first().map(|j| j.id));
    let play = lead.map_or_else(|| "-".into(), |lead| {
        (b.app.play_joint, b.app.playing) = (Some(lead), true);
        let times = said(frames(b, 40, |_, _| Vec::new()));
        b.app.playing = false;
        times
    });
    let first = b.app.doc.parts[0].id;
    let moved = said(frames(b, 20, |b, i| {
        if let Some(p) = b.app.doc.part_mut(first) {
            p.transform.pos[0] += if i % 2 == 0 { 1.0 } else { -1.0 };
        }
        Vec::new()
    }));
    // To an empty project and back: all shapes are needed again.
    b.app.new_tab(Default::default(), None);
    b.settle();
    let tabs = said(frames(b, 11, |b, _| {
        b.app.switch_tab(1 - b.app.active_tab);
        Vec::new()
    }));
    println!("{name:<12} {:>4} parts | still {still} | mouse {over} | play {play} | change {moved} | tab {tabs}", b.app.doc.parts.len());
}

#[test]
#[ignore = "measures"]
fn how_fast_the_window_is() {
    println!("ms for a frame: middle (longest)");
    let mut b = Bench::new("speed-empty");
    b.boxes(1);
    measure("one box", &mut b);
    let mut b = Bench::new("speed-chain");
    for i in 0..3 {
        b.app.run_command("add_chain_drive", json!({"driver_teeth": 13, "driven_teeth": 36, "center_distance": 130, "position": [0, i * 130, 0]})).unwrap();
    }
    measure("chains", &mut b);
    let Some(folder) = std::env::var_os("MECHWRIGHT_SPEED") else { return };
    let mut files: Vec<_> = std::fs::read_dir(folder).unwrap().flatten().map(|f| f.path()).filter(|f| f.extension().is_some_and(|e| e == "gpb")).collect();
    files.sort();
    for file in files {
        let name = file.file_stem().unwrap().to_string_lossy().into_owned();
        let mut b = Bench::new(&format!("speed-{name}"));
        let doc = gp_kernel::scene::Document::from_json(&std::fs::read_to_string(&file).unwrap()).unwrap();
        b.app.new_tab(doc, None);
        b.app.close_tab(0);
        measure(&name, &mut b);
    }
}

#[test]
fn the_window_rests_when_nothing_happens_and_wakes_when_something_does() {
    let soon = std::time::Duration::from_millis(100);
    let mut b = Bench::new("speed-rest");
    b.boxes(2);
    // The print check works beside it for a moment, and a wheel turns.
    for _ in 0..1000 {
        b.frame(Vec::new());
        if b.rests > soon {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(b.rests > soon, "drawn again after {:?}: {:?}", b.rests, b.ctx.repaint_causes());
    b.frame(vec![Event::PointerMoved(pos2(300.0, 300.0))]);
    b.frame(Vec::new());
    assert!(b.rests < soon);
    b.frame(vec![Event::PointerGone]);
    for _ in 0..30 {
        b.frame(Vec::new());
    }
    assert!(b.rests > soon, "drawn again after {:?}", b.rests);
    b.app.doc.parts[0].transform.pos[0] += 1.0;
    b.frame(Vec::new());
    assert!(b.rests < soon, "what changed has to come to rest");
}
