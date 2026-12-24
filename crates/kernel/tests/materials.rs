use std::collections::HashSet;
use std::f64::consts::PI;

use gp_kernel::Solid;
use gp_kernel::glam::{DMat4, DVec3};
use gp_kernel::materials::{
    self, Axis, FixedEnd, LoadCase, PrintSettings, Process, Requirements, StrengthKind,
    SuggestionKind, Verdict, analyse, effective_section, mass_grams, section_properties,
    weakest_section,
};
use gp_kernel::mesh::BoolOp;
use gp_kernel::shape::{Fill, Shape, build};
use gp_kernel::text::NoFonts;

fn solid(shape: &Shape) -> Solid {
    build(shape, &Fill::Solid, &NoFonts).expect("shape builds")
}

/// A bar `len` long in X, `b` wide in Y and `h` tall in Z, sitting on Z = 0.
fn bar(len: f64, b: f64, h: f64) -> Solid {
    solid(&Shape::Box { size: [len, b, h] })
}

/// A round tube standing along Z.
fn tube(outer: f64, inner: f64, height: f64) -> Solid {
    let cyl = |r: f64, h: f64| {
        solid(&Shape::Cylinder { radius: r, top_radius: r, height: h, segments: 256 })
    };
    let hole = cyl(inner, height + 2.0).translated(DVec3::new(0.0, 0.0, -1.0));
    cyl(outer, height).boolean(&hole, BoolOp::Subtract).expect("tube")
}

fn within(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * b.abs()
}

fn mat(id: &str) -> &'static materials::Material {
    materials::find(id).unwrap_or_else(|| panic!("{id} is in the library"))
}

fn one_sentence(e: &gp_kernel::KernelError) -> String {
    let s = e.to_string();
    assert!(s.len() > 15 && !s.contains('\n'), "not a plain sentence: {s}");
    s
}

#[test]
fn library_parses_with_sane_values() {
    let lib = materials::library();
    assert!((25..=35).contains(&lib.len()), "{} materials", lib.len());
    let ids: HashSet<_> = lib.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids.len(), lib.len(), "ids must be unique");
    for m in lib {
        let id = &m.id;
        m.validate().unwrap_or_else(|e| panic!("{e}"));
        assert!((0.8..=2.0).contains(&m.density_g_cm3), "{id} density");
        assert!((5.0..=150.0).contains(&m.tensile_strength_mpa), "{id} strength");
        assert!((5.0..=15_000.0).contains(&m.tensile_modulus_mpa), "{id} modulus");
        assert!((0.5..=1000.0).contains(&m.elongation_percent), "{id} elongation");
        assert!(m.layer_adhesion_factor > 0.2 && m.layer_adhesion_factor <= 1.0, "{id} adhesion");
        assert!((1..=5).contains(&m.relative_cost), "{id} cost");
        assert!(m.typical_price_per_kg_usd.is_some_and(|p| (10.0..=600.0).contains(&p)), "{id} price");
        assert!(m.heat_deflection_c.is_none_or(|t| (40.0..=300.0).contains(&t)), "{id} HDT");
        assert!(!m.source.is_empty() && !m.notes.is_empty(), "{id} needs a source and notes");
        assert!(!m.good_for.is_empty() && !m.avoid_for.is_empty(), "{id} needs uses");
        // A stiff material cannot be listed as rubber-like and the reverse.
        assert_eq!(m.flexible, m.tensile_modulus_mpa < 200.0, "{id} flexible flag");
        match m.process {
            Process::Fdm => {
                let (n, b) = (m.nozzle_c.expect("nozzle range"), m.bed_c.expect("bed range"));
                assert!(n[0] < n[1] && n[0] >= 180.0 && n[1] <= 450.0, "{id} nozzle");
                assert!(b[0] <= b[1] && b[1] <= 170.0, "{id} bed");
                assert!(m.layer_adhesion_factor <= 0.85, "{id}: filament parts are weaker across layers");
            }
            Process::Resin | Process::Sls => {
                assert!(m.layer_adhesion_factor >= 0.85, "{id} adhesion");
                assert!(m.nozzle_c.is_none(), "{id} has no nozzle");
            }
        }
    }
    for id in ["pla", "pla-plus", "petg", "abs", "asa", "hips", "tpu-95a", "tpu-85a", "pa6", "pa12",
        "pa-cf", "petg-cf", "pla-cf", "pc", "pc-abs", "pp", "pvb", "peek", "pei-9085",
        "resin-standard", "resin-tough", "resin-rigid", "resin-flexible", "resin-high-temp",
        "resin-castable", "sls-pa12", "mjf-pa12", "sls-pa11", "mjf-pa11"]
    {
        assert!(ids.contains(id), "{id} is missing");
    }
    assert_eq!(mat("pla").tensile_strength_kind, StrengthKind::Yield);
}

#[test]
fn unknown_material_is_reported() {
    assert!(materials::find("unobtainium").is_none());
    let e = materials::require("unobtainium").expect_err("unknown id");
    assert!(one_sentence(&e).contains("unobtainium"));
}

#[test]
fn user_folder_is_loaded_and_mistakes_are_explained() {
    let dir = std::env::temp_dir().join(format!("gp_materials_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(materials::load_folder(&dir), (vec![], vec![]), "a missing folder is just empty");
    std::fs::create_dir_all(&dir).unwrap();

    let mut mine = mat("petg").clone();
    mine.id = "my-petg".into();
    mine.tensile_strength_mpa = 44.0;
    let mut broken = mine.clone();
    broken.id = "bad-density".into();
    broken.density_g_cm3 = -1.0;
    std::fs::write(dir.join("a.json"), serde_json::to_string(&vec![&mine, &broken]).unwrap()).unwrap();
    std::fs::write(dir.join("b.json"), "{ not json").unwrap();
    std::fs::write(dir.join("c.json"), r#"{"materials":[{"id":"half","name":"Half"}]}"#).unwrap();
    std::fs::write(dir.join("notes.txt"), "ignored").unwrap();

    let (found, problems) = materials::load_folder(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(found, vec![mine]);
    assert_eq!(problems.len(), 3, "{problems:?}");
    assert!(problems[0].contains("a.json") && problems[0].contains("bad-density"));
    assert!(problems[1].contains("b.json"));
    assert!(problems[2].contains("c.json") && problems[2].contains("half"));
}

#[test]
fn rectangular_section_matches_closed_form() {
    let (b, h) = (12.0, 7.0);
    let s = section_properties(&bar(80.0, b, h), Axis::X, 13.0).unwrap();
    // Cut across X: u is Y (the width), v is Z (the height).
    assert!(within(s.area, b * h, 0.01));
    assert!(within(s.ixx, b * h.powi(3) / 12.0, 0.01), "ixx {}", s.ixx);
    assert!(within(s.iyy, h * b.powi(3) / 12.0, 0.01), "iyy {}", s.iyy);
    assert!(s.ixy.abs() < 1e-6 * s.ixx);
    assert!(s.centroid[0].abs() < 1e-9 && (s.centroid[1] - h / 2.0).abs() < 1e-9);
    assert!((s.extents[1][0] - s.extents[0][0] - b).abs() < 1e-9);
    assert!((s.extents[1][1] - s.extents[0][1] - h).abs() < 1e-9);

    // The same bar cut across Y and Z shows its other faces.
    let y = section_properties(&bar(80.0, b, h), Axis::Y, 0.0).unwrap();
    // Cut across Y: u is Z, v is X.
    assert!(within(y.area, 80.0 * h, 0.01));
    assert!(within(y.ixx, h * 80f64.powi(3) / 12.0, 0.01));
    assert!(within(y.iyy, 80.0 * h.powi(3) / 12.0, 0.01));
    let z = section_properties(&bar(80.0, b, h), Axis::Z, 3.0).unwrap();
    assert!(within(z.area, 80.0 * b, 0.01));
    assert!(within(z.ixx, 80.0 * b.powi(3) / 12.0, 0.01));
}

#[test]
fn tube_section_matches_closed_form() {
    let (ro, ri): (f64, f64) = (10.0, 7.0);
    let s = section_properties(&tube(ro, ri, 30.0), Axis::Z, 15.0).unwrap();
    let area = PI * (ro * ro - ri * ri);
    let i = PI / 4.0 * (ro.powi(4) - ri.powi(4));
    assert!(within(s.area, area, 0.01), "area {} vs {area}", s.area);
    assert!(within(s.ixx, i, 0.01), "ixx {} vs {i}", s.ixx);
    assert!(within(s.iyy, i, 0.01), "iyy {} vs {i}", s.iyy);
    assert_eq!(s.outline.len(), 2, "outer loop and hole");

    // Off-centre parts are measured about their own centroid.
    let moved = tube(ro, ri, 30.0).translated(DVec3::new(40.0, -25.0, 0.0));
    let m = section_properties(&moved, Axis::Z, 15.0).unwrap();
    assert!(within(m.ixx, i, 0.01) && within(m.iyy, i, 0.01));
    assert!((m.centroid[0] - 40.0).abs() < 1e-6 && (m.centroid[1] + 25.0).abs() < 1e-6);
}

#[test]
fn weakest_section_finds_the_neck() {
    // A 10 x 10 bar with a 6 mm hole drilled through its middle.
    let drill = solid(&Shape::Cylinder { radius: 3.0, top_radius: 3.0, height: 20.0, segments: 64 })
        .translated(DVec3::new(0.0, 0.0, -5.0));
    let part = bar(60.0, 10.0, 10.0).boolean(&drill, BoolOp::Subtract).unwrap();
    let w = weakest_section(&part, Axis::X, 61).unwrap();
    assert!(w.at.abs() < 0.6, "neck found at {}", w.at);
    assert!(within(w.area, 100.0 - 6.0 * 10.0, 0.02), "area {}", w.area);
    assert!(weakest_section(&part, Axis::X, 0).is_err());
}

#[test]
fn shells_and_infill_reduce_the_section_as_documented() {
    let s = section_properties(&bar(80.0, 20.0, 10.0), Axis::X, 0.0).unwrap();
    let solid = effective_section(&s, &PrintSettings::solid()).unwrap();
    assert!(within(solid.area, 200.0, 1e-6) && within(solid.ixx, s.ixx, 1e-6));

    let set = PrintSettings { walls_mm: 1.0, infill_percent: 20.0, layer_direction: Axis::Z };
    let e = effective_section(&s, &set).unwrap();
    // Core is 18 x 8; 20 % infill counts as 0.2 * (0.5 + 0.1) = 12 % of solid.
    assert!(within(materials::infill_factor(20.0), 0.12, 1e-12));
    assert!(within(e.core_area, 18.0 * 8.0, 1e-4), "core {}", e.core_area);
    assert!(within(e.area, 200.0 - 0.88 * 144.0, 1e-4), "area {}", e.area);
    let ixx = 20.0 * 1000.0 / 12.0 - 0.88 * 18.0 * 512.0 / 12.0;
    assert!(within(e.ixx, ixx, 1e-4), "ixx {} vs {ixx}", e.ixx);
    assert!(within(e.edge_distance[1], 5.0, 1e-9));

    // Shells thicker than half the part leave no infill at all.
    let thick = PrintSettings { walls_mm: 6.0, infill_percent: 0.0, layer_direction: Axis::Z };
    assert!(within(effective_section(&s, &thick).unwrap().area, 200.0, 1e-9));
}

#[test]
fn cantilever_matches_the_textbook() {
    let (len, b, h, force) = (100.0, 10.0, 5.0, 10.0);
    let pla = mat("pla");
    let load = LoadCase::Cantilever {
        force_n: force,
        along: Axis::X,
        load_dir: Axis::Z,
        fixed_end: FixedEnd::Min,
    };
    let r = analyse(&bar(len, b, h), pla, &PrintSettings::solid(), &load, None).unwrap();
    let sigma = 6.0 * force * len / (b * h * h);
    let inertia = b * h.powi(3) / 12.0;
    let delta = force * len.powi(3) / (3.0 * pla.tensile_modulus_mpa * inertia);
    assert!(within(r.max_stress_mpa, sigma, 0.02), "stress {} vs {sigma}", r.max_stress_mpa);
    assert!(within(r.deflection_mm, delta, 0.02), "deflection {} vs {delta}", r.deflection_mm);
    assert!(r.at < -49.0, "highest stress is at the clamped end, got {}", r.at);
    assert!(within(r.safety_factor, pla.tensile_strength_mpa / sigma, 0.02));
    assert!(!r.across_layers);
    assert_eq!(r.target_safety_factor, 2.0);
    assert!(r.buckling_load_n.is_none());
    assert!(r.assumptions.len() >= 6);
    assert!(r.assumptions[0].contains("not a finite-element analysis"));
    assert!(r.assumptions.iter().any(|a| a.contains("Stress concentrations")));

    // Clamping the other end, or loading sideways, follows the same formulas.
    let other = LoadCase::Cantilever {
        force_n: force,
        along: Axis::X,
        load_dir: Axis::Y,
        fixed_end: FixedEnd::Max,
    };
    let r = analyse(&bar(len, b, h), pla, &PrintSettings::solid(), &other, None).unwrap();
    assert!(within(r.max_stress_mpa, 6.0 * force * len / (h * b * b), 0.02));
    assert!(r.at > 49.0);
}

#[test]
fn simply_supported_beam_matches_the_textbook() {
    let (len, b, h, force) = (120.0, 8.0, 6.0, 30.0);
    let petg = mat("petg");
    let load = LoadCase::SimplySupported { force_n: force, along: Axis::X, load_dir: Axis::Z };
    let r = analyse(&bar(len, b, h), petg, &PrintSettings::solid(), &load, None).unwrap();
    let inertia = b * h.powi(3) / 12.0;
    let sigma = force * len / 4.0 * (h / 2.0) / inertia;
    let delta = force * len.powi(3) / (48.0 * petg.tensile_modulus_mpa * inertia);
    assert!(within(r.max_stress_mpa, sigma, 0.02), "stress {} vs {sigma}", r.max_stress_mpa);
    assert!(within(r.deflection_mm, delta, 0.02), "deflection {} vs {delta}", r.deflection_mm);
    assert!(r.at.abs() < 1e-6, "highest stress is mid-span");
}

#[test]
fn tension_and_compression_match_the_textbook() {
    let pla = mat("pla");
    // A 6 x 6 post, 120 mm tall along Z.
    let post = bar(6.0, 6.0, 120.0);
    let solid_print = PrintSettings::solid();
    let pull = LoadCase::Tension { force_n: 360.0, axis: Axis::Z };
    let r = analyse(&post, pla, &solid_print, &pull, None).unwrap();
    assert!(within(r.max_stress_mpa, 10.0, 0.01));
    assert!(within(r.deflection_mm, 360.0 * 120.0 / (pla.tensile_modulus_mpa * 36.0), 0.01));
    assert!(r.across_layers);
    assert!(within(r.allowable_stress_mpa, 51.0 * pla.layer_adhesion_factor, 1e-9));

    let push = LoadCase::Compression { force_n: 360.0, axis: Axis::Z };
    let r = analyse(&post, pla, &solid_print, &push, None).unwrap();
    assert!(within(r.max_stress_mpa, 10.0, 0.01));
    assert!(!r.across_layers, "pressing layers together does not use layer adhesion");
    // Euler, fixed at the bed and free at the top: pi² E I / (2 L)².
    let euler = PI * PI * pla.tensile_modulus_mpa * (6f64.powi(4) / 12.0) / (240f64 * 240.0);
    let p = r.buckling_load_n.expect("compression reports a buckling load");
    assert!(within(p, euler, 0.01), "buckling {p} vs {euler}");
    // This slender post buckles long before the plastic is crushed.
    assert!(within(r.safety_factor, euler / 360.0, 0.01));
    assert_eq!(r.verdict, Verdict::Fails);
    assert!(r.assumptions.iter().any(|a| a.contains("Euler")));
}

#[test]
fn layers_weaken_filament_parts_but_not_resin() {
    let cube = solid(&Shape::Box { size: [20.0, 20.0, 20.0] });
    let set = PrintSettings::default();
    let run = |id: &str, axis: Axis| {
        analyse(&cube, mat(id), &set, &LoadCase::Tension { force_n: 500.0, axis }, None).unwrap()
    };
    let (z, x) = (run("petg", Axis::Z), run("petg", Axis::X));
    assert!(within(z.max_stress_mpa, x.max_stress_mpa, 1e-6), "same section either way");
    assert!(z.across_layers && !x.across_layers);
    assert!(within(z.safety_factor, x.safety_factor * mat("petg").layer_adhesion_factor, 1e-6));
    assert!(z.safety_factor < x.safety_factor);

    let (z, x) = (run("resin-standard", Axis::Z), run("resin-standard", Axis::X));
    assert!(within(z.safety_factor, x.safety_factor, 1e-6));

    // Turning the part on the bed moves the weak direction with it.
    let turned = PrintSettings { layer_direction: Axis::X, ..set };
    let pull_x = LoadCase::Tension { force_n: 500.0, axis: Axis::X };
    assert!(analyse(&cube, mat("petg"), &turned, &pull_x, None).unwrap().across_layers);
}

#[test]
fn more_material_never_lowers_the_safety_factor() {
    let part = bar(100.0, 16.0, 12.0);
    let pla = mat("pla");
    let loads = [
        LoadCase::Cantilever { force_n: 40.0, along: Axis::X, load_dir: Axis::Z, fixed_end: FixedEnd::Min },
        LoadCase::SimplySupported { force_n: 200.0, along: Axis::X, load_dir: Axis::Y },
        LoadCase::Tension { force_n: 900.0, axis: Axis::X },
        LoadCase::Compression { force_n: 900.0, axis: Axis::X },
    ];
    for load in &loads {
        let sf = |walls_mm: f64, infill_percent: f64| {
            let s = PrintSettings { walls_mm, infill_percent, layer_direction: Axis::Z };
            let r = analyse(&part, pla, &s, load, None).unwrap();
            (r.safety_factor, r.deflection_mm, r.mass_g)
        };
        let mut last = sf(0.8, 0.0);
        for infill in [5.0, 10.0, 20.0, 35.0, 50.0, 75.0, 100.0] {
            let now = sf(0.8, infill);
            assert!(now.0 >= last.0 - 1e-9, "{load:?}: infill {infill} lowered the safety factor");
            assert!(now.1 <= last.1 + 1e-12, "{load:?}: infill {infill} raised the deflection");
            assert!(now.2 > last.2, "{load:?}: more infill weighs more");
            last = now;
        }
        let mut last = sf(0.4, 15.0);
        for walls in [0.8, 1.2, 1.6, 2.4, 4.0, 6.0, 8.0] {
            let now = sf(walls, 15.0);
            assert!(now.0 >= last.0 - 1e-9, "{load:?}: walls {walls} lowered the safety factor");
            last = now;
        }
        // Shells that meet in the middle are the same as printing solid.
        assert!(within(sf(8.0, 15.0).0, sf(0.8, 100.0).0, 1e-6));
    }
}

#[test]
fn a_failing_part_gets_computed_suggestions_that_reach_the_target() {
    // Layers stack along the beam, so bending pulls them apart.
    let part = bar(100.0, 16.0, 12.0);
    let pla = mat("pla");
    let set = PrintSettings { walls_mm: 0.8, infill_percent: 10.0, layer_direction: Axis::X };
    let load = LoadCase::Cantilever {
        force_n: 36.0,
        along: Axis::X,
        load_dir: Axis::Z,
        fixed_end: FixedEnd::Min,
    };
    let target = 2.0;
    let r = analyse(&part, pla, &set, &load, Some(target)).unwrap();
    assert!(r.safety_factor < target, "safety factor {}", r.safety_factor);
    assert_ne!(r.verdict, Verdict::Ok);
    assert!(r.across_layers);
    assert!(r.suggestions.len() >= 4, "{:#?}", r.suggestions);

    let mut kinds = HashSet::new();
    for (i, s) in r.suggestions.iter().enumerate() {
        assert!(s.predicted_safety_factor >= target, "{s:?}");
        assert!(s.text.ends_with('.'));
        if i > 0 {
            assert!(r.suggestions[i - 1].extra_cost_usd <= s.extra_cost_usd, "cheapest first");
        }
        // Applying the suggestion and running the estimate again must give
        // the safety factor that was promised.
        let again = |part: &Solid, m: &materials::Material, set: &PrintSettings| {
            analyse(part, m, set, &load, Some(target)).unwrap()
        };
        let check = match &s.kind {
            SuggestionKind::RaiseInfill { infill_percent } => {
                assert!(*infill_percent > set.infill_percent && *infill_percent <= 100.0);
                kinds.insert("infill");
                again(&part, pla, &PrintSettings { infill_percent: *infill_percent, ..set })
            }
            SuggestionKind::ThickenShells { walls_mm } => {
                assert!(*walls_mm > set.walls_mm);
                kinds.insert("walls");
                again(&part, pla, &PrintSettings { walls_mm: *walls_mm, ..set })
            }
            SuggestionKind::ScaleSection { percent } => {
                assert!(*percent > 100.0);
                kinds.insert("scale");
                let k = percent / 100.0;
                // Thicken across X about the bar's own axis (it sits on Z = 0).
                let grown = part
                    .translated(DVec3::new(0.0, 0.0, -6.0))
                    .transformed(&DMat4::from_scale(DVec3::new(1.0, k, k)));
                again(&grown, pla, &set)
            }
            SuggestionKind::Reorient { layer_direction } => {
                assert_ne!(*layer_direction, Axis::X);
                assert_eq!(s.extra_mass_g, 0.0);
                kinds.insert("reorient");
                again(&part, pla, &PrintSettings { layer_direction: *layer_direction, ..set })
            }
            SuggestionKind::SwitchMaterial { material_id } => {
                let m = mat(material_id);
                assert_eq!(m.process, pla.process);
                assert!(!m.flexible);
                kinds.insert("material");
                again(&part, m, &set)
            }
        };
        assert!(
            within(check.safety_factor, s.predicted_safety_factor, 1e-3),
            "{:?}: promised {} but got {}",
            s.kind,
            s.predicted_safety_factor,
            check.safety_factor
        );
        assert_eq!(check.verdict, Verdict::Ok);
        assert!(check.suggestions.is_empty(), "nothing to suggest once the target is met");
        if !matches!(s.kind, SuggestionKind::Reorient { .. }) {
            assert!(within(check.mass_g - r.mass_g, s.extra_mass_g, 0.05), "{:?} mass", s.kind);
        }
    }
    for k in ["scale", "reorient", "material"] {
        assert!(kinds.contains(k), "no {k} suggestion in {:#?}", r.suggestions);
    }
    assert!(kinds.contains("infill") || kinds.contains("walls"));

    // The smallest step is suggested: one infill step less would not do.
    if let Some(p) = r.suggestions.iter().find_map(|s| match s.kind {
        SuggestionKind::RaiseInfill { infill_percent } => Some(infill_percent),
        _ => None,
    }) {
        let less = PrintSettings { infill_percent: p - 5.0, ..set };
        assert!(analyse(&part, pla, &less, &load, Some(target)).unwrap().safety_factor < target);
    }
}

#[test]
fn mass_and_cost_follow_volume_and_settings() {
    let cube = solid(&Shape::Box { size: [20.0, 20.0, 20.0] });
    let pla = mat("pla");
    let full = mass_grams(cube.volume(), cube.surface_area(), pla, &PrintSettings::solid()).unwrap();
    assert!(within(full, 8.0 * pla.density_g_cm3, 1e-6), "{full} g");
    let light = mass_grams(cube.volume(), cube.surface_area(), pla, &PrintSettings::default()).unwrap();
    // 1.2 mm shells and 20 % infill: well under solid, well over infill alone.
    assert!(light < 0.7 * full && light > 0.3 * full, "{light} g");
    let price = pla.typical_price_per_kg_usd.unwrap();
    assert!(within(materials::print_cost_usd(full, pla), full / 1000.0 * price, 1e-12));

    let r = analyse(&cube, pla, &PrintSettings::solid(), &LoadCase::Tension { force_n: 10.0, axis: Axis::X }, None)
        .unwrap();
    assert!(within(r.mass_g, full, 1e-9) && r.cost_usd > 0.0);
}

#[test]
fn zero_force_is_fine() {
    let load = LoadCase::Cantilever { force_n: 0.0, along: Axis::X, load_dir: Axis::Z, fixed_end: FixedEnd::Max };
    let r = analyse(&bar(50.0, 10.0, 4.0), mat("abs"), &PrintSettings::default(), &load, None).unwrap();
    assert_eq!(r.max_stress_mpa, 0.0);
    assert_eq!(r.deflection_mm, 0.0);
    assert!(r.safety_factor.is_infinite());
    assert_eq!(r.verdict, Verdict::Ok);
    assert!(r.suggestions.is_empty());
}

#[test]
fn bad_input_gives_error_sentences() {
    let part = bar(100.0, 10.0, 5.0);
    let pla = mat("pla");
    let ok_load = LoadCase::Tension { force_n: 10.0, axis: Axis::X };
    let ok_set = PrintSettings::default();

    let e = section_properties(&part, Axis::X, 80.0).expect_err("plane misses the part");
    let s = one_sentence(&e);
    assert!(s.contains("misses the part") && s.contains("X = 80"), "{s}");
    assert!(section_properties(&part, Axis::Z, f64::NAN).is_err());

    let bad_sets = [
        PrintSettings { infill_percent: -5.0, ..ok_set },
        PrintSettings { infill_percent: 140.0, ..ok_set },
        PrintSettings { infill_percent: f64::NAN, ..ok_set },
        PrintSettings { walls_mm: 0.0, ..ok_set },
        PrintSettings { walls_mm: -1.0, ..ok_set },
    ];
    for set in &bad_sets {
        one_sentence(&analyse(&part, pla, set, &ok_load, None).expect_err("bad settings"));
        assert!(mass_grams(100.0, 100.0, pla, set).is_err());
        let s = section_properties(&part, Axis::X, 0.0).unwrap();
        assert!(effective_section(&s, set).is_err());
    }
    let s = one_sentence(&analyse(&part, pla, &bad_sets[0], &ok_load, None).err().unwrap());
    assert!(s.contains("infill"), "{s}");

    let bad_loads = [
        LoadCase::Tension { force_n: -1.0, axis: Axis::X },
        LoadCase::Compression { force_n: f64::INFINITY, axis: Axis::X },
        LoadCase::Cantilever { force_n: 5.0, along: Axis::X, load_dir: Axis::X, fixed_end: FixedEnd::Min },
        LoadCase::SimplySupported { force_n: 5.0, along: Axis::Y, load_dir: Axis::Y },
    ];
    for load in &bad_loads {
        one_sentence(&analyse(&part, pla, &ok_set, load, None).expect_err("bad load"));
    }
    for target in [0.5, 0.0, -2.0, f64::NAN] {
        one_sentence(&analyse(&part, pla, &ok_set, &ok_load, Some(target)).expect_err("bad target"));
    }
    let mut broken = pla.clone();
    broken.tensile_modulus_mpa = 0.0;
    one_sentence(&analyse(&part, &broken, &ok_set, &ok_load, None).expect_err("bad material"));
    assert!(mass_grams(-1.0, 10.0, pla, &ok_set).is_err());

    // Two separate blocks are not one beam.
    let far = bar(10.0, 10.0, 5.0).translated(DVec3::new(200.0, 0.0, 0.0));
    let two = part.boolean(&far, BoolOp::Add).unwrap();
    let s = one_sentence(&analyse(&two, pla, &ok_set, &ok_load, None).expect_err("gap"));
    assert!(s.contains("not in one piece"), "{s}");
}

#[test]
fn recommendations_respect_the_requirements() {
    let all = materials::recommend_materials(&Requirements::default());
    assert_eq!(all.len(), materials::library().len());
    assert!(all.windows(2).all(|w| w[0].score >= w[1].score), "best first");
    assert!(all.iter().all(|r| !r.reasons.is_empty()));

    let hot_outdoor = materials::recommend_materials(&Requirements {
        min_temp_c: Some(80.0),
        outdoor: true,
        flexible: Some(false),
        process: Some(Process::Fdm),
        ..Requirements::default()
    });
    assert!(!hot_outdoor.is_empty());
    assert_eq!(hot_outdoor[0].material.id, "asa");
    for r in &hot_outdoor {
        let m = &r.material;
        assert!(m.uv_resistant && !m.flexible && m.process == Process::Fdm);
        assert!(m.heat_deflection_c.unwrap() >= 80.0);
        assert!(r.reasons.iter().any(|s| s.contains("80 °C")));
    }

    let soft = materials::recommend_materials(&Requirements { flexible: Some(true), ..Requirements::default() });
    assert!(!soft.is_empty() && soft.iter().all(|r| r.material.flexible));

    let cheap = materials::recommend_materials(&Requirements { max_cost: Some(1), ..Requirements::default() });
    assert!(!cheap.is_empty() && cheap.iter().all(|r| r.material.relative_cost == 1));

    let impossible = materials::recommend_materials(&Requirements {
        min_temp_c: Some(400.0),
        ..Requirements::default()
    });
    assert!(impossible.is_empty());

    // Nothing is ever declared food safe.
    let food = materials::recommend_materials(&Requirements { food_contact: true, ..Requirements::default() });
    assert_eq!(food.len(), all.len(), "asking about food contact filters nothing in or out");
    for r in &food {
        assert!(r.cautions.iter().any(|c| c.contains("Food contact cannot be confirmed")));
        assert!(!r.reasons.iter().any(|s| s.to_lowercase().contains("food")));
    }
}
