//! Lessons about the way from the design to the printer.

use super::*;
use crate::flow;

pub static LESSONS: [Lesson; 3] = [
    Lesson {
        key: "fix",
        group: "lessons-printing",
        icon: icon::WRENCH,
        begin: |app| {
            let wide = app.settings.print.size[0];
            given(app, Shape::Box { size: [30.0, 30.0, 10.0] }, [-25.0, 0.0, 15.0]);
            given(app, Shape::Box { size: [40.0, 30.0, 14.0] }, [wide / 2.0, 0.0, 0.0]);
            app.doc.add(Shape::Box { size: [40.0, 30.0, 25.0] }, Fill::Shell { wall: 0.3, open_top: true, infill: 0.0 }, Transform::at([25.0, 0.0, 0.0]));
            app.views[0].distance = 1.6 * wide.clamp(160.0, 320.0);
        },
        steps: &[
            read(&[mark(&[On(0, [0.5, 0.0, 0.5])], Say::Tell("air")), mark(&[On(1, [0.5, 0.5, 1.0])], Say::Tell("edge"))]),
            step(&[mark(&[Named("flow-print")], Say::Click)], &[Click(Named("flow-print"))], |a, _| a.flow.step == flow::Step::Print),
            step(&[mark(&[Named("fix-show-air")], Say::Click)], &[Click(Named("fix-show-air")), Do::Rest(1.0)], |a, _| a.selection[..] == [a.doc.parts[0].id]),
            step(&[mark(&[Named("fix-put-down")], Say::Click)], &[Click(Named("fix-put-down"))], |a, t| moved(a, t, 0, 2)),
            step(
                &[mark(&[Plate(-20.0, 45.0)], Say::Click)],
                &[Click(Plate(-20.0, 45.0)), Press(Key::F), Do::Rest(1.0)],
                |a, t| a.selection.is_empty() && a.views[0].distance > 1.3 * t.views[0].distance,
            ),
            step(&[mark(&[Named("fix-thicken")], Say::Click)], &[Click(Named("fix-thicken"))], reshaped),
            step(&[mark(&[Named("fix-centre")], Say::Click)], &[Click(Named("fix-centre"))], |a, t| moved(a, t, 1, 0)),
            read(&[mark(&[Named("flow-print")], Say::Tell("green"))]),
        ],
    },
    Lesson {
        key: "split",
        group: "lessons-printing",
        icon: icon::SCISSORS,
        begin: |app| {
            let long = app.settings.print.size[0].max(app.settings.print.size[1]) * 1.5;
            given(app, Shape::Box { size: [long, 40.0, 24.0] }, [0.0, 0.0, 0.0]);
            app.views[0].distance = 1.7 * long;
        },
        steps: &[
            step(&[mark(&[Named("flow-print")], Say::Click)], &[Click(Named("flow-print"))], |a, _| a.flow.step == flow::Step::Print),
            step(&[mark(&[Named("fix-split")], Say::Click)], &[Click(Named("fix-split"))], |a, _| form_is(a, "modify-split")),
            step(
                &[mark(&[Says("form-join"), Says("join-dovetail")], Say::Click)],
                &[Click(Says("form-join")), Click(Says("join-dovetail")), Do::Rest(1.0)],
                |a, _| word(a, "join") == Some("dovetail"),
            ),
            step(&[mark(&[Named("form-do")], Say::Click)], &[Click(Named("form-do"))], more_parts),
            read(&[mark(&[Top(0, 0.5, 0.5)], Say::Tell("piece"))]),
            read(&[mark(&[Named("flow-print")], Say::Tell("ready"))]),
        ],
    },
    Lesson {
        key: "slicer",
        group: "lessons-printing",
        icon: icon::EXPORT,
        begin: |app| {
            given(app, Shape::Box { size: [50.0, 40.0, 14.0] }, [-10.0, 0.0, 0.0]);
            given(app, Shape::Box { size: [24.0, 24.0, 14.0] }, [45.0, 0.0, 0.0]);
        },
        steps: &[
            step(&[mark(&[Named("flow-print")], Say::Click)], &[Click(Named("flow-print"))], |a, _| a.flow.step == flow::Step::Print),
            read(&[mark(&[Named("printer-size")], Say::Tell("size")), mark(&[Named("printer-nozzle")], Say::Tell("nozzle"))]),
            read(&[mark(&[Named("slicer-open")], Say::Tell("open"))]),
            step(&[mark(&[Says("file-export")], Say::Click)], &[Click(Says("file-export"))], |a, _| a.export_form.is_some()),
            step(
                &[mark(&[Named("file-formats"), Words("STEP")], Say::Click)],
                &[Click(Named("file-formats")), Click(Words("STEP")), Do::Rest(1.0)],
                |a, _| a.export_form.as_ref().is_some_and(|c| c.format == "step"),
            ),
            read(&[mark(&[Says("export-per-part")], Say::Tell("files"))]),
            step(&[mark(&[Says("action-cancel")], Say::Click)], &[Click(Says("action-cancel"))], |a, _| a.export_form.is_none()),
        ],
    },
];
