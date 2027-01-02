//! The brick calculation against formulas that are known to be right.

use std::sync::atomic::AtomicBool;

use gp_kernel::fea::{self, Load, Outcome, Setup, Watch};
use gp_kernel::glam::{DMat4, DQuat, DVec3};
use gp_kernel::materials::{self, Axis, Lasting, PrintSettings};
use gp_kernel::shape::{Fill, Shape, build};
use gp_kernel::text::NoFonts;
use gp_kernel::Solid;

/// A bar from x = 0 to its length, its middle on the X axis.
fn bar(size: [f64; 3]) -> Solid {
    build(&Shape::Box { size }, &Fill::Solid, &NoFonts).unwrap().translated(DVec3::new(size[0] / 2.0, 0.0, -size[2] / 2.0))
}

fn solve(solid: &Solid, held: DVec3, loads: &dyn Fn(&dyn Fn(DVec3) -> fea::Patch) -> Vec<Load>, settings: PrintSettings, cells: usize) -> Outcome {
    let mesh = solid.mesh();
    let face = |p: DVec3| fea::patch(&mesh, &[(p, None)]);
    let setup = Setup { solid, material: materials::find("pla").unwrap(), settings, held: face(held), loads: loads(&face), cells };
    fea::study(&setup, &Watch { stop: &AtomicBool::new(false), progress: &|_| {} }).unwrap()
}

fn near(got: f64, want: f64, within: f64, what: &str) {
    let off = (got / want - 1.0) * 100.0;
    println!("{what}: {got:.4}, by hand {want:.4}, {off:+.2} %");
    assert!(off.abs() <= within, "{what}: {got}, by hand {want}");
}

#[test]
fn a_cantilever_bends_as_beam_theory_says() {
    let (l, b, h, f) = (100.0, 10.0, 10.0, 20.0);
    let e = materials::find("pla").unwrap().tensile_modulus_mpa;
    let i = b * h * h * h / 12.0;
    // Timoshenko: bending and shear.
    let want = f * l * l * l / (3.0 * e * i) + f * l / (5.0 / 6.0 * e / (2.0 * (1.0 + fea::POISSON)) * b * h);
    for (cells, within) in [(1000, 2.0), (10_000, 1.0), (80_000, 1.0)] {
        let start = std::time::Instant::now();
        let o = solve(&bar([l, b, h]), DVec3::ZERO, &|face| vec![Load::Force { on: face(DVec3::new(l, 0.0, 0.0)), newton: DVec3::NEG_Z * f }], PrintSettings::solid(), cells);
        println!("{} bricks of {:?}, {:?}", o.cells, o.cell, start.elapsed());
        near(o.most_moved, want, within, "tip");
        let (_, stress, _) = o.at(DVec3::new(l / 2.0, 0.0, h / 2.0)).unwrap();
        near(stress, f * l / 2.0 * h / 2.0 / i, 1.0, "stress half way");
        near(o.total_force.z, -f, 1e-6, "force");
        assert!(o.weakest.at.x < 0.15 * l, "{:?}", o.weakest);
        near(o.weakest.stress, f * l * h / 2.0 / i, 12.0, "highest stress");
    }
}

#[test]
fn a_pulled_bar_stretches_and_layers_part_first() {
    let (l, a, f) = (60.0, 100.0, 500.0);
    let pla = materials::find("pla").unwrap();
    let pull = |up| solve(&bar([l, 10.0, 10.0]), DVec3::ZERO, &|face| vec![Load::Force { on: face(DVec3::new(l, 0.0, 0.0)), newton: DVec3::X * f }], PrintSettings { layer_direction: up, ..PrintSettings::solid() }, 10_000);
    let o = pull(Axis::Z);
    let (_, stress, _) = o.at(DVec3::new(l / 2.0, 0.0, 0.0)).unwrap();
    near(stress, f / a, 0.5, "stress");
    let tip = o.at(DVec3::new(l, 0.0, 0.0)).unwrap().2;
    near(tip.x, f * l / (a * pla.tensile_modulus_mpa), 1.0, "stretch");
    assert!(!o.weakest.layers);
    let upright = pull(Axis::X);
    assert!(upright.weakest.layers);
    let used = upright.at(DVec3::new(l / 2.0, 0.0, 0.0)).unwrap().0;
    near(used, f / a / (pla.tensile_strength_mpa * pla.layer_adhesion_factor), 0.5, "use across layers");
}

/// One calculation tells what every other material would do, also when the
/// layers part in one and the plastic breaks in another.
#[test]
fn other_materials_need_no_second_calculation() {
    let solid = bar([40.0, 8.0, 6.0]);
    for (by_weight, lasting, up) in [(false, Lasting::Short, Axis::Z), (true, Lasting::Long, Axis::Z), (false, Lasting::Often, Axis::X)] {
        let run = |id: &str| {
            let m = materials::find(id).unwrap().under(lasting);
            let load = if by_weight { Load::Weight { down: DVec3::NEG_Z } } else { Load::Force { on: on(&solid, DVec3::X * 40.0, DVec3::X), newton: DVec3::new(0.0, 0.0, -20.0) } };
            let setup = Setup { solid: &solid, material: &m, settings: PrintSettings { layer_direction: up, ..PrintSettings::solid() }, held: on(&solid, DVec3::ZERO, DVec3::NEG_X), loads: vec![load], cells: 4000 };
            fea::study(&setup, &Watch { stop: &AtomicBool::new(false), progress: &|_| {} }).unwrap()
        };
        let first = run("pla");
        let all = first.others(materials::find("pla").unwrap(), by_weight, lasting, 2.0);
        for id in ["petg", "pa-cf", "tpu-95a"] {
            let (said, own) = (all.iter().find(|o| o.material.id == id).unwrap(), run(id));
            assert!((said.safety / own.weakest.safety - 1.0).abs() < 1e-3, "{id}: {} {}", said.safety, own.weakest.safety);
            assert!((said.moved / own.most_moved - 1.0).abs() < 1e-3 && (said.mass_g / own.mass_g - 1.0).abs() < 1e-6, "{id}");
        }
        assert!(all.iter().all(|o| o.material.process == materials::Process::Fdm));
        let holding = all.iter().take_while(|o| o.safety >= 2.0).count();
        assert!(all[holding..].iter().all(|o| o.safety < 2.0) && all[..holding].windows(2).all(|w| w[0].cost_usd <= w[1].cost_usd));
    }
}

/// Half of a beam on two supports, pushed in the middle, is a cantilever
/// pushed at its end with half the force. Here the whole beam is modelled:
/// held in the middle, both ends pushed up.
#[test]
fn a_beam_on_two_supports() {
    let (l, b, h, f) = (120.0, 8.0, 12.0, 60.0);
    // A thin collar round the middle is what the beam is held by.
    let collar = build(&Shape::Box { size: [1.0, b, 1.0] }, &Fill::Solid, &NoFonts).unwrap().translated(DVec3::new(l / 2.0, 0.0, h / 2.0));
    let beam = bar([l, b, h]);
    let whole = beam.boolean(&collar, gp_kernel::mesh::BoolOp::Add).unwrap();
    let e = materials::find("pla").unwrap().tensile_modulus_mpa;
    let i = b * h * h * h / 12.0;
    let o = solve(&whole, DVec3::new(l / 2.0, 0.0, h / 2.0 + 1.0), &|face| [0.0, l].map(|x| Load::Force { on: face(DVec3::new(x, 0.0, 0.0)), newton: DVec3::Z * f / 2.0 }).to_vec(), PrintSettings::solid(), 40_000);
    let middle = o.at(DVec3::new(l / 2.0, 0.0, 0.0)).unwrap().2.z;
    let end = o.at(DVec3::new(0.0, 0.0, 0.0)).unwrap().2.z;
    let shear = f / 2.0 * l / 2.0 / (5.0 / 6.0 * e / (2.0 * (1.0 + fea::POISSON)) * b * h);
    near(end - middle, f * l * l * l / (48.0 * e * i) + shear, 4.0, "sag");
    near(o.at(DVec3::new(l / 4.0, 0.0, -h / 2.0)).unwrap().1, f / 2.0 * l / 4.0 * h / 2.0 / i, 1.5, "stress a quarter along");
}

#[test]
fn weight_pressure_and_infill() {
    let (l, b, h) = (100.0, 10.0, 5.0);
    let pla = materials::find("pla").unwrap();
    let (e, i) = (pla.tensile_modulus_mpa, b * h * h * h / 12.0);
    let own = solve(&bar([l, b, h]), DVec3::ZERO, &|_| vec![Load::Weight { down: DVec3::NEG_Z }], PrintSettings::solid(), 10_000);
    let w = pla.density_g_cm3 * 1e-6 * 9.81 * b * h;
    near(own.most_moved, w * l.powi(4) / (8.0 * e * i), 1.5, "own weight");
    near(own.mass_g, pla.density_g_cm3 * l * b * h / 1000.0, 0.01, "mass");
    let p = 0.02;
    let o = solve(&bar([l, b, h]), DVec3::ZERO, &|face| vec![Load::Pressure { on: face(DVec3::new(l / 2.0, 0.0, h / 2.0)), mpa: p }], PrintSettings::solid(), 10_000);
    near(o.most_moved, p * b * l.powi(4) / (8.0 * e * i), 1.5, "pressure");
    near(o.total_force.z, -p * b * l, 1e-6, "force of the pressure");
    // Walls count in full, what is inside as sparse infill does.
    let (b, h, t) = (20.0, 20.0, 2.0);
    let settings = PrintSettings { walls_mm: t, infill_percent: 20.0, layer_direction: Axis::Z };
    let o = solve(&bar([l, b, h]), DVec3::ZERO, &|face| vec![Load::Force { on: face(DVec3::new(l, 0.0, 0.0)), newton: DVec3::NEG_Z * 50.0 }], settings, 40_000);
    let inside = (b - 2.0 * t) * (h - 2.0 * t).powi(3) / 12.0;
    let i = b * h.powi(3) / 12.0 - inside * (1.0 - materials::infill_factor(20.0));
    let bend = 50.0 * l.powi(3) / (3.0 * e * i);
    println!("infill: {} against bending alone {bend}", o.most_moved);
    // Shear in the thin webs adds to it.
    assert!(o.most_moved > 0.98 * bend && o.most_moved < 1.12 * bend);
}

#[test]
fn a_round_rod_and_a_hole_in_a_plate() {
    let (l, r, f) = (100.0, 6.0, 30.0);
    let rod = build(&Shape::Cylinder { radius: r, top_radius: r, height: l, segments: 96 }, &Fill::Solid, &NoFonts).unwrap();
    let pla = materials::find("pla").unwrap();
    let i = std::f64::consts::PI * r.powi(4) / 4.0;
    let o = solve(&rod, DVec3::ZERO, &|face| vec![Load::Force { on: face(DVec3::new(0.0, 0.0, l)), newton: DVec3::X * f }], PrintSettings::solid(), 60_000);
    near(o.most_moved, f * l.powi(3) / (3.0 * pla.tensile_modulus_mpa * i), 3.0, "rod");
    near(o.at(DVec3::new(r, 0.0, l / 2.0)).unwrap().1, f * l / 2.0 * r / i, 10.0, "stress on the rod");
    assert!(o.weakest.layers && o.weakest.at.z < 0.15 * l);
    // Kirsch: three times the stress at the edge of a small hole.
    let (w, t) = (60.0, 4.0);
    let hole = build(&Shape::Cylinder { radius: 3.0, top_radius: 3.0, height: 20.0, segments: 64 }, &Fill::Solid, &NoFonts).unwrap().translated(DVec3::new(50.0, 0.0, -10.0));
    let plate = bar([100.0, w, t]).boolean(&hole, gp_kernel::mesh::BoolOp::Subtract).unwrap();
    let o = solve(&plate, DVec3::ZERO, &|face| vec![Load::Force { on: face(DVec3::new(100.0, 0.0, 0.0)), newton: DVec3::X * 2400.0 }], PrintSettings::solid(), 300_000);
    println!("hole: {} bricks {:?}, {:?}", o.cells, o.cell, o.weakest);
    near(o.weakest.stress, 3.0 * 10.0, 20.0, "edge of a hole");
}

#[test]
fn it_says_what_is_missing_and_stops_when_told() {
    let solid = bar([50.0, 10.0, 10.0]);
    let mesh = solid.mesh();
    let pla = materials::find("pla").unwrap();
    let face = |x: f64| fea::patch(&mesh, &[(DVec3::new(x, 0.0, 0.0), None)]);
    let go = |held, loads, stop: bool| {
        let s = Setup { solid: &solid, material: pla, settings: PrintSettings::default(), held, loads, cells: 5000 };
        fea::study(&s, &Watch { stop: &AtomicBool::new(stop), progress: &|_| {} }).err().map(|e| e.to_string())
    };
    let push = || vec![Load::Force { on: face(50.0), newton: DVec3::Z }];
    assert!(go(Vec::new(), push(), false).unwrap().contains("held"));
    assert!(go(face(0.0), Vec::new(), false).unwrap().contains("pushes"));
    assert!(go(face(0.0), push(), true).unwrap().contains(fea::STOPPED));
    assert!(go(face(0.0), push(), false).is_none());
    // A piece that hangs in the air cannot be pushed.
    let apart = solid.boolean(&solid.translated(DVec3::Z * 40.0), gp_kernel::mesh::BoolOp::Add).unwrap();
    let mesh = apart.mesh();
    let at = |z: f64| fea::patch(&mesh, &[(DVec3::new(0.0, 0.0, z), Some(DVec3::NEG_X))]);
    let s = Setup { solid: &apart, material: pla, settings: PrintSettings::solid(), held: at(0.0), loads: vec![Load::Force { on: at(40.0), newton: DVec3::Z }], cells: 5000 };
    let e = fea::study(&s, &Watch { stop: &AtomicBool::new(false), progress: &|_| {} }).err().unwrap().to_string();
    assert!(e.contains("hang together"), "{e}");
}

fn try_solve(solid: &Solid, held: fea::Patch, load: Load, cells: usize) -> Result<Outcome, String> {
    let setup = Setup { solid, material: materials::find("pla").unwrap(), settings: PrintSettings::solid(), held, loads: vec![load], cells };
    fea::study(&setup, &Watch { stop: &AtomicBool::new(false), progress: &|_| {} }).map_err(|e| e.to_string())
}

fn on(solid: &Solid, p: DVec3, n: DVec3) -> fea::Patch {
    fea::patch(&solid.mesh(), &[(p, Some(n))])
}

fn block(size: [f64; 3], at: DVec3) -> Solid {
    build(&Shape::Box { size }, &Fill::Solid, &NoFonts).unwrap().translated(at)
}

/// The bricks join both sides of a slit that is narrower than they are.
#[test]
fn a_narrow_slit_is_never_called_strong() {
    use gp_kernel::mesh::BoolOp;
    for slit in [0.2, 0.4, 0.8] {
        for cells in [fea::USUAL_CELLS / 8, fea::USUAL_CELLS] {
            let bar = block([80.0, 40.0, 10.0], DVec3::ZERO).boolean(&block([76.0, slit, 20.0], DVec3::new(4.0, 0.0, -5.0)), BoolOp::Subtract).unwrap();
            let o = try_solve(&bar, on(&bar, DVec3::new(-40.0, 0.0, 5.0), DVec3::NEG_X), Load::Force { on: on(&bar, DVec3::new(40.0, 10.0, 5.0), DVec3::X), newton: DVec3::Y * 40.0 }, cells).unwrap();
            println!("slit {slit}, {cells}: {:?} {:?}, bricks {:?}", o.weakest.safety, o.bridged, o.cell);
            assert!(o.bridged.is_some_and(|g| (g - slit).abs() < 0.01) && matches!(o.doubt(2.0), Some(fea::Doubt::Gaps(_))));
        }
    }
    // A gap that the bricks do show, and round holes, are nothing to doubt.
    let wide = block([80.0, 40.0, 10.0], DVec3::ZERO).boolean(&block([76.0, 6.0, 20.0], DVec3::new(4.0, 0.0, -5.0)), BoolOp::Subtract).unwrap();
    let drill = build(&Shape::Cylinder { radius: 2.5, top_radius: 2.5, height: 40.0, segments: 48 }, &Fill::Solid, &NoFonts).unwrap();
    let holes = [-20.0, 0.0, 20.0].iter().fold(block([80.0, 40.0, 10.0], DVec3::ZERO), |b, x| b.boolean(&drill.translated(DVec3::new(*x, 0.0, -10.0)), BoolOp::Subtract).unwrap());
    let ball = build(&Shape::Sphere { radius: 15.0, segments: 48 }, &Fill::Solid, &NoFonts).unwrap();
    for solid in [wide, holes, ball] {
        let (low, high) = solid.bounds();
        let way = DVec3::X;
        let o = try_solve(&solid, on(&solid, DVec3::new(low.x, 10.0, 5.0), -way), Load::Weight { down: DVec3::NEG_Z }, fea::USUAL_CELLS);
        let Ok(o) = o else { continue };
        println!("{:?}: {:?} thin {:?}", high - low, o.bridged, o.thin_safety);
        assert!(o.bridged.is_none() && o.doubt(2.0).is_none());
    }
}

/// What is in doubt is worked out again with the gaps wide open: a pack of
/// leaves is never called stronger than its leaves, and a part whose gap
/// does not matter is no longer in doubt.
#[test]
fn a_doubt_about_gaps_is_settled_the_safe_way() {
    use gp_kernel::mesh::BoolOp;
    let sure = |solid: &Solid, newton: f64| {
        let setup = Setup {
            solid,
            material: materials::find("pla").unwrap(),
            settings: PrintSettings::solid(),
            held: on(solid, DVec3::new(-40.0, 1.0, 5.0), DVec3::NEG_X),
            loads: vec![Load::Force { on: on(solid, DVec3::new(40.0, 1.0, 5.0), DVec3::X), newton: DVec3::Y * newton }],
            cells: fea::USUAL_CELLS,
        };
        fea::study_surely(&setup, 2.0, &Watch { stop: &AtomicBool::new(false), progress: &|_| {} }).unwrap()
    };
    let whole = block([80.0, 20.0, 10.0], DVec3::ZERO);
    // Four leaves held together at both ends only.
    let leaves = [-5.0, 0.0, 5.0].iter().fold(whole.clone(), |b, y| b.boolean(&block([72.0, 0.2, 20.0], DVec3::new(0.0, *y, -5.0)), BoolOp::Subtract).unwrap());
    let (solid, pack) = (sure(&whole, 20.0), sure(&leaves, 20.0));
    println!("whole {:.1}, leaves {:.1}, {:?} {:?}", solid.weakest.safety, pack.weakest.safety, pack.bridged, pack.opened);
    assert!(solid.doubt(2.0).is_none() && solid.opened.is_none());
    assert!(pack.opened.is_some_and(|g| (g - 0.2).abs() < 0.01) && pack.weakest.safety < 0.4 * solid.weakest.safety);
    // With a load the whole bar would carry and the leaves would not, it is
    // never called good.
    let much = 20.0 * solid.weakest.safety / 2.2;
    let pack = sure(&leaves, much);
    assert!(pack.weakest.safety < 2.0 || pack.doubt(2.0).is_some(), "{:.1}", pack.weakest.safety);
    // A slit at the far corner that hardly matters.
    let nick = whole.boolean(&block([10.0, 0.2, 20.0], DVec3::new(37.0, 7.0, -5.0)), BoolOp::Subtract).unwrap();
    let o = sure(&nick, 20.0);
    assert!(o.doubt(2.0).is_none() && o.weakest.safety > 0.8 * solid.weakest.safety, "{:.1} {:?}", o.weakest.safety, o.bridged);
}

#[test]
fn loose_pieces_are_named_and_never_joined() {
    use gp_kernel::mesh::BoolOp;
    let one = block([30.0; 3], DVec3::ZERO);
    for gap in [0.2, 0.5, 1.0, 3.0] {
        let far = one.translated(DVec3::X * (30.0 + gap));
        let both = one.boolean(&far, BoolOp::Add).unwrap();
        let held = on(&both, DVec3::new(-15.0, 0.0, 15.0), DVec3::NEG_X);
        for (x, n) in [(45.0 + gap, DVec3::X), (15.0 + gap, DVec3::NEG_X)] {
            for cells in [2000, 40_000] {
                let e = try_solve(&both, held.clone(), Load::Force { on: on(&both, DVec3::new(x, 0.0, 15.0), n), newton: DVec3::X * 100.0 }, cells).err().unwrap();
                assert!(e.contains("hang together"), "{e}");
            }
        }
        let o = try_solve(&both, held, Load::Weight { down: DVec3::NEG_Z }, 5000).unwrap();
        assert_eq!(o.loose, 1);
        near(o.mass_g, materials::find("pla").unwrap().density_g_cm3 * 27.0, 0.1, "only the piece that is held");
    }
    // A hollow inside is not a loose piece.
    let hollow = one.boolean(&block([10.0; 3], DVec3::Z * 10.0), BoolOp::Subtract).unwrap();
    let o = try_solve(&hollow, on(&hollow, DVec3::new(-15.0, 0.0, 15.0), DVec3::NEG_X), Load::Weight { down: DVec3::NEG_Z }, 5000).unwrap();
    assert_eq!(o.loose, 0);
    near(o.mass_g, materials::find("pla").unwrap().density_g_cm3 * 26.0, 0.1, "a hollow block");
}

/// By hand 33 MPa at the root of the tab: 1.5 times the load at most.
#[test]
fn a_thin_arm_on_a_bulky_part_is_seen() {
    let cube = block([60.0; 3], DVec3::ZERO);
    for (thick, force) in [(0.6, 1.0), (0.8, 2.0)] {
        let whole = cube.boolean(&block([21.0, 10.0, thick], DVec3::new(39.5, 0.0, 30.3)), gp_kernel::mesh::BoolOp::Add).unwrap();
        for (cells, _) in [(fea::USUAL_CELLS / 8, ""), (fea::USUAL_CELLS, ""), (fea::MOST_CELLS, "")] {
            let o = try_solve(&whole, on(&whole, DVec3::new(-30.0, 0.0, 30.0), DVec3::NEG_X), Load::Force { on: on(&whole, DVec3::new(50.0, 0.0, 30.3 + thick / 2.0), DVec3::X), newton: DVec3::NEG_Z * force }, cells).unwrap();
            println!("tab {thick}, {cells}: {:.1}, thin {:?}, error {:.2}", o.weakest.safety, o.thin_safety, o.grid_error);
            assert!(o.weakest.safety < 2.0 || o.doubt(2.0).is_some());
        }
    }
}

/// A bar pressed on its whole top is pulled most right under the load.
#[test]
fn the_weakest_place_may_be_under_the_load() {
    let b = bar([100.0, 10.0, 10.0]);
    let settings = PrintSettings { layer_direction: Axis::X, ..PrintSettings::solid() };
    for (cells, within) in [(fea::USUAL_CELLS / 8, 20.0), (fea::USUAL_CELLS, 20.0)] {
        let o = solve(&b, DVec3::ZERO, &|face| vec![Load::Pressure { on: face(DVec3::new(50.0, 0.0, 5.0)), mpa: 0.08 }], settings, cells);
        assert!(o.weakest.layers);
        near(o.weakest.safety, 1.49, within, "pressed from above");
    }
}

/// Long thin triangles once took gigabytes.
#[test]
fn a_long_rod_held_by_its_side_is_quick() {
    let rod = build(&Shape::Cylinder { radius: 6.0, top_radius: 6.0, height: 300.0, segments: 360 }, &Fill::Solid, &NoFonts).unwrap();
    let held = on(&rod, DVec3::new(6.0, 0.0, 150.0), DVec3::X);
    let start = std::time::Instant::now();
    let o = try_solve(&rod, held.clone(), Load::Force { on: on(&rod, DVec3::Z * 300.0, DVec3::Z), newton: DVec3::X }, 10_000);
    println!("{:?} {:?}", start.elapsed(), o.as_ref().map(|o| o.weakest.safety));
    assert!(try_solve(&rod, held.clone(), Load::Force { on: held, newton: DVec3::X }, 2000).err().unwrap().contains("as well as pushed"));
}

/// The bricks make steps in a wall at an angle. What it says must not depend
/// on how the wall stands in the grid.
#[test]
fn a_wall_at_an_angle_says_the_same_as_a_straight_one() {
    let (l, b, h, f) = (60.0, 10.0, 3.0, 20.0);
    let i = b * h * h * h / 12.0;
    std::thread::scope(|scope| {
        for (deg, cells, within) in [(5.0f64, 40_000, 7.0), (15.0, 40_000, 7.0), (30.0, 40_000, 5.0), (45.0, 40_000, 5.0), (30.0, 5_000, 10.0)] {
            scope.spawn(move || {
                let turn = DQuat::from_rotation_y(deg.to_radians());
                let solid = bar([l, b, h]).transformed(&DMat4::from_quat(turn));
                let o = solve(&solid, turn * DVec3::ZERO, &|face| vec![Load::Force { on: face(turn * DVec3::X * l), newton: turn * DVec3::NEG_Z * f }], PrintSettings::solid(), cells);
                for k in 0..20 {
                    let x = l * (0.4 + 0.01 * f64::from(k));
                    for side in [1.0, -1.0] {
                        let stress = o.at(turn * DVec3::new(x, 1.3, side * h / 2.0)).unwrap().1;
                        near(stress, f * (l - x) * h / 2.0 / i, within, &format!("{deg} degrees, {cells}, at {x:.1}"));
                    }
                }
                // No false peak where the slanted end is held in steps.
                assert!(o.weakest.stress < 1.08 * f * l * h / 2.0 / i, "{deg}: {:?}", o.weakest);
                let (lo, hi) = (turn.inverse() * o.weakest.at).to_array().into_iter().zip([l / 2.0, 0.0, 0.0]).zip([l, b, h]).fold((0.0f64, 0.0f64), |m, ((p, c), s)| (m.0.min(s / 2.0 - (p - c).abs()), m.1.max(p)));
                assert!(lo > -0.05, "the weakest place lies on the part: {lo}, {hi}");
            });
        }
    });
}
