//! Lessons about what parts are made of, and whether they hold.

use super::mechanisms::tool;
use super::parts::from_library;
use super::*;
use crate::flow;

pub static LESSONS: [Lesson; 4] = [
    Lesson {
        key: "colours",
        group: "lessons-testing",
        icon: icon::PALETTE,
        begin: |app| {
            given(app, Shape::Box { size: [50.0, 40.0, 14.0] }, [-10.0, 0.0, 0.0]);
            given(app, Shape::Box { size: [24.0, 24.0, 14.0] }, [45.0, 0.0, 0.0]);
        },
        steps: &[
            step(&[mark(&[Named("flow-materials")], Say::Click)], &[Click(Named("flow-materials"))], |a, _| a.flow.step == flow::Step::Materials),
            step(&[mark(&[Top(1, 0.5, 0.5)], Say::Click)], &[Click(Top(1, 0.5, 0.5))], |a, _| a.selection[..] == [a.doc.parts[1].id]),
            step(
                &[mark(&[Says("filament-new")], Say::Click)],
                &[Click(Says("filament-new"))],
                |a, t| a.doc.parts.iter().zip(&t.doc.parts).any(|(a, b)| a.color != b.color),
            ),
            step(
                &[mark(&[Named("filament-material"), Words("PETG")], Say::Click)],
                &[Click(Named("filament-material")), Click(Words("PETG"))],
                |a, _| a.doc.parts.iter().any(|p| p.material.as_deref() == Some("petg")),
            ),
            step(
                &[mark(&[Says("filaments-surfaces")], Say::Click), mark(&[Top(0, 0.5, 0.5)], Say::Tell("top"))],
                &[Click(Says("filaments-surfaces")), Click(Top(0, 0.5, 0.5))],
                |a, _| a.doc.parts.iter().any(|p| !p.surfaces.is_empty()),
            ),
            read(&[mark(&[Says("filaments-parts")], Say::Tell("parts")), mark(&[Says("print-material")], Say::Tell("help"))]),
        ],
    },
    Lesson {
        key: "hold",
        group: "lessons-testing",
        icon: icon::SCALES,
        begin: |app| {
            given(app, Shape::Box { size: [80.0, 30.0, 4.0] }, [0.0, 0.0, 0.0]);
            app.doc.parts[0].material = Some("pla".into());
        },
        steps: &[
            read(&[mark(&[On(0, [1.0, 0.5, 0.5])], Say::Tell("wall")), mark(&[Top(0, 0.4, 0.5)], Say::Tell("load"))]),
            step(&[mark(&[Named("flow-strength")], Say::Click)], &[Click(Named("flow-strength"))], |a, _| crate::strength::is_open(a)),
            step(
                &[mark(&[Says("stress-pick-held")], Say::Click), mark(&[On(0, [1.0, 0.5, 0.5])], Say::Tell("end"))],
                &[Click(Says("stress-pick-held")), Click(On(0, [1.0, 0.5, 0.5]))],
                |a, _| a.stress.faces().0 > 0,
            ),
            step(
                &[mark(&[Says("stress-pick-pushed")], Say::Click), mark(&[Top(0, 0.4, 0.5)], Say::Tell("top"))],
                &[Click(Says("stress-pick-pushed")), Click(Top(0, 0.4, 0.5))],
                |a, _| a.stress.faces().1 > 0,
            ),
            step(&[mark(&[Named("load-newton")], Say::Adjust)], &[Set(Named("load-newton"), "150")], |a, _| a.stress.force() > 50.0),
            step(&[mark(&[Says("stress-run")], Say::Click)], &[Click(Says("stress-run"))], |a, _| crate::strength::safety(a).is_some()),
            step(
                &[mark(&[Named("stress-show-bend")], Say::Click), mark(&[Named("stress-show-stress")], Say::Tell("stress"))],
                &[Click(Named("stress-show-bend")), Do::Rest(1.5)],
                |a, _| a.stress.shows_bending(),
            ),
            step(
                &[mark(&[Named("flow-build"), Named("label-height")], Say::Adjust)],
                &[Click(Named("flow-build")), Click(Top(0, 0.5, 0.5)), Set(Named("label-height"), "10")],
                reshaped,
            ),
            step(
                &[mark(&[Named("flow-strength"), Says("stress-again")], Say::Click)],
                &[Click(Named("flow-strength")), Click(Says("stress-again"))],
                |a, _| crate::strength::safety(a).is_some(),
            ),
            read(&[mark(&[Named("stress-show-idle")], Say::Tell("idle"))]),
        ],
    },
    Lesson {
        key: "gearload",
        group: "lessons-testing",
        icon: icon::BARBELL,
        begin: |app| tool(app, "add_gear_pair", serde_json::json!({ "module": 1, "teeth": 16, "mate_teeth": 40, "thickness": 5, "bore": 4 })),
        steps: &[
            read(&[mark(&[Top(0, 0.5, 0.75)], Say::Tell("motor")), mark(&[Top(1, 0.5, 0.75)], Say::Tell("wheel"))]),
            step(
                &[mark(&[Named("flow-test"), Says("modify-gear-load")], Say::Click)],
                &[Click(Named("flow-test")), Click(Says("modify-gear-load"))],
                |a, _| form_is(a, "modify-gear-load"),
            ),
            read(&[mark(&[Says("load-gear")], Say::Tell("gear")), mark(&[Says("load-torque")], Say::Tell("torque"))]),
            step(
                &[mark(&[Says("form-material"), Words(NYLON)], Say::Click)],
                &[Click(Says("form-material")), Click(Words(NYLON)), Do::Rest(1.0)],
                |a, _| word(a, "material") == Some("pa-cf"),
            ),
            step(&[mark(&[Says("load-torque")], Say::Adjust)], &[Set(Says("load-torque"), "180"), Do::Rest(1.0)], |a, _| value(a, "torque").is_some_and(|t| t <= 200.0)),
            read(&[]),
        ],
    },
    Lesson {
        key: "fittest",
        group: "lessons-testing",
        icon: icon::TEST_TUBE,
        begin: |_| {},
        steps: &[
            from_library!("library-tests", "add-fit-test"),
            step(&[mark(&[Named("form-do")], Say::Click)], &[Do::Rest(1.0), Click(Named("form-do"))], more_parts),
            read(&[mark(&[On(1, [0.02, 0.5, 1.0])], Say::Tell("pins")), mark(&[Top(2, 0.3, 0.5)], Say::Tell("tongue"))]),
            step(
                &[mark(&[Named("flow-print"), Named("print-accept")], Say::Click)],
                &[Do::Rest(1.0), Click(Named("flow-print")), Click(Named("print-accept"))],
                |a, _| !a.print.accepted.is_empty(),
            ),
            read(&[]),
            read(&[mark(&[Says("menu-edit")], Say::Tell("settings"))]),
        ],
    },
];

const NYLON: &str = "Nylon PA6-CF (carbon fibre)";
