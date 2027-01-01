//! Paths drawn and changed with the mouse, in the window.

use super::*;
use crate::access::tests::Bench;
use crate::app::Mode;
use crate::camera::ViewKind;
use crate::path_edit::path_of;
use eframe::egui::{Event, Key, Modifiers, PointerButton};

/// A window with one view from above.
fn bench(name: &str) -> Bench {
    let mut b = Bench::new(name);
    b.app.settings.four_views = false;
    b.app.settings.start_screen = false;
    b.app.start = Default::default();
    let index = b.app.active_view;
    b.app.views[index].kind = ViewKind::Top;
    b.settle();
    b
}

/// Where a place on the plate is on screen.
fn at(b: &Bench, x: f64, y: f64) -> Pos2 {
    place(b, DVec3::new(x, y, 0.0))
}

fn place(b: &Bench, p: DVec3) -> Pos2 {
    let index = b.app.active_view;
    b.app.views[index].project(b.app.view_rects[index], p).unwrap()
}

fn button(pos: Pos2, pressed: bool, modifiers: Modifiers) -> Event {
    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers }
}

fn click_with(b: &mut Bench, pos: Pos2, m: Modifiers) {
    b.frame(vec![Event::ModifiersChanged(m), Event::PointerMoved(pos)]);
    b.frame(vec![button(pos, true, m)]);
    b.frame(vec![button(pos, false, m)]);
    b.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
}

fn click(b: &mut Bench, x: f64, y: f64) {
    let p = at(b, x, y);
    click_with(b, p, Modifiers::NONE);
}

fn drag_px(b: &mut Bench, from: Pos2, to: Pos2, m: Modifiers) {
    b.frame(vec![Event::ModifiersChanged(m), Event::PointerMoved(from)]);
    b.frame(vec![button(from, true, m)]);
    b.frame(vec![Event::PointerMoved(from + (to - from) * 0.5)]);
    b.frame(vec![Event::PointerMoved(to)]);
    b.frame(vec![button(to, false, m)]);
    b.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
}

fn drag(b: &mut Bench, from: [f64; 2], to: [f64; 2], m: Modifiers) {
    let (from, to) = (at(b, from[0], from[1]), at(b, to[0], to[1]));
    drag_px(b, from, to, m);
}

fn drawn(b: &Bench) -> Vec<Knot> {
    points(&b.app).to_vec()
}

fn near(a: DVec3, x: f64, y: f64) -> bool {
    (a - DVec3::new(x, y, 0.0)).length() < 1e-6
}

fn last(b: &Bench) -> PathShape {
    path_of(&b.app, b.app.doc.parts.last().unwrap().id).expect("a path").clone()
}

#[test]
fn the_pen_sets_corners_and_curves_and_takes_hold_of_both_again() {
    let mut b = bench("pen-draw");
    b.press(Modifiers::NONE, Key::P);
    assert!(b.app.tool == Tool::Pen);
    click(&mut b, 0.0, 0.0);
    drag(&mut b, [40.0, 0.0], [50.0, 10.0], Modifiers::NONE);
    click(&mut b, 80.0, 0.0);
    let pts = drawn(&b);
    assert_eq!(pts.len(), 3);
    assert!(pts[0].is_corner() && pts[2].is_corner());
    assert!(near(pts[1].place(), 40.0, 0.0) && near(pts[1].tip(true), 50.0, 10.0) && near(pts[1].tip(false), 30.0, -10.0), "{:?}", pts[1]);
    // A point that is there is moved, and no other one is set.
    drag(&mut b, [40.0, 0.0], [40.0, 20.0], Modifiers::NONE);
    let pts = drawn(&b);
    assert!(pts.len() == 3 && near(pts[1].place(), 40.0, 20.0) && near(pts[1].tip(true), 50.0, 30.0), "{pts:?}");
    // A handle takes the other one along; with Alt it goes alone.
    drag(&mut b, [50.0, 30.0], [60.0, 20.0], Modifiers::NONE);
    let k = drawn(&b)[1];
    assert!(near(k.tip(true), 60.0, 20.0) && k.back[0] < -1.0 && k.back[1].abs() < 1e-6, "{k:?}");
    drag(&mut b, [60.0, 20.0], [40.0, 40.0], Modifiers::ALT);
    let k2 = drawn(&b)[1];
    assert!(near(k2.tip(true), 40.0, 40.0) && k2.back == k.back && k2.free, "{k2:?}");
    // Alt on a point: curve or corner.
    let p = at(&b, 40.0, 20.0);
    click_with(&mut b, p, Modifiers::ALT);
    assert!(drawn(&b)[1].is_corner());
    b.press(Modifiers::NONE, Key::Backspace);
    assert_eq!(drawn(&b).len(), 2);
    click(&mut b, 80.0, 10.0);
    b.press(Modifiers::NONE, Key::Enter);
    b.settle();
    // A path, selected, with its points open for changing.
    let path = last(&b);
    assert!(path.is_line() && !path.closed && path.knots.len() == 3);
    assert!(b.app.mode == Mode::Edit && b.app.tool == Tool::Select && b.app.selection.len() == 1);
    b.app.undo();
    b.settle();
    assert!(b.app.doc.parts.is_empty() && b.app.mode == Mode::Object, "one step to undo");
}

fn triangle(b: &mut Bench, key: Key) {
    b.press(Modifiers::NONE, key);
    for (x, y) in [(0.0, 0.0), (60.0, 0.0), (60.0, 50.0)] {
        click(b, x, y);
    }
}

/// The middle of a control with this name.
fn control(b: &mut Bench, name: &str) -> Option<Pos2> {
    let nodes = b.frame(Vec::new());
    let node = nodes.iter().find(|n| n.1.label() == Some(name) || n.1.value() == Some(name))?;
    let r = node.1.bounds()?;
    Some(Pos2::new(((r.x0 + r.x1) / 2.0) as f32, ((r.y0 + r.y1) / 2.0) as f32))
}

#[test]
fn over_the_first_point_a_card_asks_about_the_loop() {
    for (answer, closed) in [("pen-close-yes", true), ("pen-close-no", false)] {
        let mut b = bench("pen-card");
        triangle(&mut b, Key::P);
        let first = at(&b, 0.0, 0.0);
        assert!(control(&mut b, &tr(answer)).is_none(), "only when it is pointed at");
        b.frame(vec![Event::PointerMoved(first)]);
        b.settle();
        let there = control(&mut b, &tr(answer)).expect("the card");
        assert!(there.distance(first) > NEAR);
        // On the way to it the card stays.
        for share in [0.3, 0.6, 1.0] {
            b.frame(vec![Event::PointerMoved(first + (there - first) * share)]);
        }
        b.frame(vec![button(there, true, Modifiers::NONE)]);
        b.frame(vec![button(there, false, Modifiers::NONE)]);
        b.settle();
        assert_eq!(last(&b).closed, closed);
    }
    // It goes with the pointer, and a click on the point itself closes.
    let mut b = bench("pen-card-away");
    triangle(&mut b, Key::P);
    let (first, away) = (at(&b, 0.0, 0.0), at(&b, 30.0, 40.0));
    b.frame(vec![Event::PointerMoved(first)]);
    b.settle();
    b.frame(vec![Event::PointerMoved(away)]);
    b.settle();
    assert!(control(&mut b, &tr("pen-close-yes")).is_none());
    click(&mut b, 0.0, 0.0);
    b.settle();
    assert!(last(&b).closed);
}

#[test]
fn walls_and_outlines_bend_too_and_stay_what_they_were_without() {
    use gp_kernel::shape::Shape;
    let kind = |b: &Bench| b.app.doc.parts.last().unwrap().shape.clone();
    // Straight ones are as before.
    let mut b = bench("pen-wall");
    triangle(&mut b, Key::L);
    b.press(Modifiers::NONE, Key::Enter);
    b.press(Modifiers::NONE, Key::Enter);
    assert!(matches!(kind(&b), Shape::Extrude { profile: Profile::Path { closed: false, ref points, .. }, .. } if points.len() == 3));
    // Around and back to the first point.
    triangle(&mut b, Key::L);
    click(&mut b, 0.0, 0.0);
    b.press(Modifiers::NONE, Key::Enter);
    assert!(matches!(kind(&b), Shape::Extrude { profile: Profile::Path { closed: true, .. }, .. }));
    // With a curve the wall is a path that stays curved.
    b.press(Modifiers::NONE, Key::L);
    click(&mut b, -60.0, 0.0);
    drag(&mut b, [-30.0, 20.0], [-20.0, 20.0], Modifiers::NONE);
    click(&mut b, 0.0, 0.0);
    b.press(Modifiers::NONE, Key::Enter);
    assert!(matches!(b.app.draft, Draft::Pull { .. }));
    b.press(Modifiers::NONE, Key::Enter);
    b.settle();
    assert!(matches!(kind(&b), Shape::Path(ref p) if p.section == Section::Wall && p.knots.len() == 3 && !p.knots[1].is_corner()));
    // And an outline what it runs around.
    b.press(Modifiers::NONE, Key::O);
    click(&mut b, -60.0, -60.0);
    drag(&mut b, [-20.0, -60.0], [-20.0, -40.0], Modifiers::NONE);
    click(&mut b, -60.0, -20.0);
    click(&mut b, -60.0, -60.0);
    b.press(Modifiers::NONE, Key::Enter);
    b.settle();
    assert!(matches!(kind(&b), Shape::Path(ref p) if p.section == Section::Filled && p.closed));
    let built = b.app.scene.built(b.app.doc.parts.last().unwrap().id).unwrap();
    assert!(built.report.is_printable() && built.report.volume > 1000.0);
}

#[test]
fn a_path_is_changed_by_dragging_and_by_the_keys() {
    let mut b = bench("pen-edit");
    triangle(&mut b, Key::P);
    b.press(Modifiers::NONE, Key::Enter);
    b.settle();
    let id = b.app.doc.parts[0].id;
    let world = |b: &Bench, i: usize| b.app.doc.pose(b.app.doc.part(id).unwrap()).transform_point3(last(b).knots[i].place());
    // The shape comes from the menu command and stands on the plate.
    crate::command::run(&mut b.app, &b.ctx.clone(), "path-round");
    b.settle();
    assert!(b.app.scene.bounds(&b.app.doc, None).unwrap().0.z.abs() < 0.02);
    let steps = b.app.undo_steps();
    drag(&mut b, [60.0, 50.0], [50.0, 60.0], Modifiers::NONE);
    b.settle();
    assert!((world(&b, 2).truncate() - gp_kernel::glam::DVec2::new(50.0, 60.0)).length() < 1e-6, "{:?}", world(&b, 2));
    assert_eq!(b.app.undo_steps(), steps + 1);
    // On the line: a new point.
    click(&mut b, 30.0, 0.0);
    b.settle();
    assert!(last(&b).knots.len() == 4 && b.app.path_edit.points == [1]);
    let p = at(&b, 30.0, 0.0);
    click_with(&mut b, p, Modifiers::ALT);
    b.settle();
    assert!(!last(&b).knots[1].is_corner());
    b.press(Modifiers::NONE, Key::ArrowUp);
    b.settle();
    assert!(world(&b, 1).y > 0.5);
    b.press(Modifiers::NONE, Key::Delete);
    b.settle();
    assert_eq!(last(&b).knots.len(), 3);
    // Ctrl goes on from the end.
    let p = at(&b, 0.0, 60.0);
    click_with(&mut b, p, Modifiers { ctrl: true, command: true, ..Modifiers::NONE });
    b.settle();
    assert!(last(&b).knots.len() == 4 && near(world(&b, 3) - DVec3::Z * world(&b, 3).z, 0.0, 60.0));
    // Esc: what is picked first, then out.
    b.press(Modifiers::NONE, Key::Escape);
    assert!(b.app.path_edit.points.is_empty() && b.app.mode == Mode::Edit);
    b.press(Modifiers::NONE, Key::Escape);
    assert!(b.app.mode == Mode::Object);
}

#[test]
fn a_slice_is_put_on_the_path_pushed_along_and_made_larger() {
    let mut b = bench("pen-slice");
    b.press(Modifiers::NONE, Key::P);
    click(&mut b, -50.0, 0.0);
    click(&mut b, 50.0, 0.0);
    b.press(Modifiers::NONE, Key::Enter);
    b.settle();
    let ctx = b.ctx.clone();
    assert!(crate::command::why_not(&b.app, "path-slice").is_some(), "a line has nothing to slice");
    crate::command::run(&mut b.app, &ctx, "path-round");
    b.settle();
    crate::command::run(&mut b.app, &ctx, "path-slice");
    b.settle();
    assert!(b.app.path_edit.adding);
    click(&mut b, 0.0, 0.0);
    b.settle();
    let path = last(&b);
    assert!(path.slices.len() == 1 && (path.slices[0].at - 0.5).abs() < 0.01 && b.app.path_edit.slice == Some(0) && !b.app.path_edit.adding);
    // Its square, seen from above at its side.
    let side = at(&b, 0.0, 5.0) - Vec2::new(0.0, 10.0);
    let to = at(&b, 0.0, 15.0) - Vec2::new(0.0, 10.0);
    drag_px(&mut b, side, to, Modifiers::NONE);
    b.settle();
    let s = last(&b).slices[0].clone();
    assert!((s.width - 30.0).abs() < 1.01 && s.height == 10.0, "{s:?}");
    // The ring itself goes along.
    drag(&mut b, [0.0, 8.0], [25.0, 8.0], Modifiers::NONE);
    b.settle();
    let s = last(&b).slices[0].clone();
    assert!((s.at - 0.75).abs() < 0.011, "{s:?}");
    // The middle puts it beside the path.
    let m = at(&b, s.at * 100.0 - 50.0, 0.0);
    let off = at(&b, s.at * 100.0 - 50.0, 6.0);
    drag_px(&mut b, m, off, Modifiers::NONE);
    b.settle();
    assert!((last(&b).slices[0].shift[0] - 6.0).abs() < 1.01, "{:?}", last(&b).slices);
    b.press(Modifiers::NONE, Key::Delete);
    b.settle();
    assert!(last(&b).slices.is_empty());
}

#[test]
fn a_shape_is_given_from_the_ring_and_everything_has_a_name() {
    let mut b = bench("pen-ring");
    triangle(&mut b, Key::P);
    b.press(Modifiers::NONE, Key::Enter);
    b.press(Modifiers::NONE, Key::Escape);
    b.settle();
    assert!(b.app.mode == Mode::Object && b.app.selection.len() == 1);
    b.press(Modifiers::SHIFT, Key::F10);
    b.settle();
    b.settle();
    let p = control(&mut b, &tr("path-apply")).expect("on the ring");
    click_with(&mut b, p, Modifiers::NONE);
    b.settle();
    let nodes = b.frame(Vec::new());
    let p = nodes.iter().find(|n| n.1.label().is_some_and(|l| l.contains(&tr("path-star"))) && n.1.bounds().is_some_and(|r| r.x0 < 1000.0)).and_then(|n| n.1.bounds()).expect("in the list");
    click_with(&mut b, Pos2::new(((p.x0 + p.x1) / 2.0) as f32, ((p.y0 + p.y1) / 2.0) as f32), Modifiers::NONE);
    b.settle();
    assert!(matches!(last(&b).section, Section::Star { points: 5, .. }), "{:?}", last(&b).section);
}
