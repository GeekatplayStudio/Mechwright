//! Lessons about the window and the tools for modeling.

use super::*;

pub static LESSONS: [Lesson; 6] = [
    Lesson {
        key: "first",
        group: "lessons-start",
        icon: icon::CUBE,
        begin: |_| {},
        steps: &[
            read(&[
                mark(&[Named("solid")], Say::Tell("tools")),
                mark(&[Named("views")], Say::Tell("view")),
                mark(&[Named("flow-test")], Say::Tell("steps")),
            ]),
            step(&[mark(&[Named("solid")], Say::Click)], &[Click(Named("solid"))], |a, _| a.tool == Tool::Box),
            step(
                &[mark(&[Plate(-25.0, 18.0)], Say::Drag)],
                &[Drag(Plate(-25.0, 18.0), Plate(25.0, -18.0))],
                |a, t| matches!(a.draft, Draft::Pull { .. }) || more_parts(a, t),
            ),
            step(&[mark(&[Plate(25.0, -18.0)], Say::Tell("up"))], &[Nudge(0.0, -110.0), Type("25"), Press(Key::Enter)], |a, _| a.draft == Draft::None && !a.doc.parts.is_empty()),
            step(&[mark(&[Top(0, 0.5, 0.5), Named("fill-hollow")], Say::Click)], &[Click(Named("fill-hollow"))], |a, _| wall(&a.doc).is_some()),
            step(
                &[mark(&[Top(0, 0.5, 0.5), Says("label-wall")], Say::Adjust)],
                &[Set(Says("label-wall"), "3")],
                |a, t| wall(&a.doc) != wall(&t.doc),
            ),
            read(&[mark(&[Named("flow-print")], Say::Tell("print")), mark(&[Says("menu-file")], Say::Tell("save"))]),
        ],
    },
    Lesson {
        key: "move",
        group: "lessons-modeling",
        icon: icon::ARROWS_OUT_CARDINAL,
        begin: |app| given(app, Shape::Box { size: [40.0, 20.0, 10.0] }, [0.0, 0.0, 0.0]),
        steps: &[
            step(&[mark(&[Top(0, 0.3, 0.5)], Say::Click)], &[Click(Top(0, 0.3, 0.5))], |a, _| a.selection.len() == 1),
            step(&[mark(&[Handle("move", 0)], Say::Drag)], &[Slide("move", 0, 30.0)], |a, t| moved(a, t, 0, 0)),
            step(&[mark(&[Ring(2, 30)], Say::Drag)], &[Drag(Ring(2, 30), Ring(2, 36))], |a, t| a.doc.parts[0].transform.rot_deg != t.doc.parts[0].transform.rot_deg),
            step(
                &[mark(&[Handle("scale", 2)], Say::Drag), mark(&[Handle("scale", 3)], Say::Tell("all"))],
                &[Slide("scale", 2, 15.0)],
                reshaped,
            ),
            step(
                &[mark(&[Named("turn-z")], Say::Adjust), mark(&[Named("place-x")], Say::Tell("place"))],
                &[Set(Named("turn-z"), "0")],
                |a, t| a.doc.parts[0].transform.rot_deg != t.doc.parts[0].transform.rot_deg,
            ),
            step(
                &[mark(&[Named("label-width")], Say::Adjust), mark(&[Named("label-height")], Say::Tell("height"))],
                &[Set(Named("label-width"), "60")],
                reshaped,
            ),
            read(&[mark(&[Says("edit-undo")], Say::Tell("undo")), mark(&[Named("size-card")], Say::Tell("card"))]),
        ],
    },
    Lesson {
        key: "copies",
        group: "lessons-modeling",
        icon: icon::COPY,
        begin: |app| {
            // An L, so that a mirrored one is seen to be another.
            let points = vec![[0.0, 0.0], [24.0, 0.0], [24.0, 6.0], [6.0, 6.0], [6.0, 16.0], [0.0, 16.0]];
            given(app, Shape::Extrude { profile: Profile::Polygon { points }, height: 6.0, top_scale: 1.0, twist_deg: 0.0, segments: 32 }, [-50.0, -30.0, 0.0]);
            app.selection = app.doc.parts.iter().map(|p| p.id).collect();
        },
        steps: &[
            step(&[mark(&[Handle("move", 0)], Say::AltDrag)], &[Pull("move", 0, 40.0)], more_parts),
            step(
                &[mark(&[Says("props-copies"), Named("copies-y")], Say::Adjust), mark(&[Named("copies-x")], Say::Tell("step"))],
                &[Click(Says("props-copies")), Set(Named("copies-x"), "0"), Set(Named("copies-y"), "25")],
                |a, t| a.copy_offset != t.copies.0 && a.copy_offset[1] != 0.0,
            ),
            step(&[mark(&[Says("props-copies-count")], Say::Adjust)], &[Set(Says("props-copies-count"), "3")], |a, _| a.copy_count > 1),
            step(
                &[mark(&[Says("props-copies-make")], Say::Click), mark(&[Says("props-copies-linked")], Say::Tell("linked"))],
                &[Click(Says("props-copies-make"))],
                more_parts,
            ),
            step(&[mark(&[Top(0, 0.1, 0.5)], Say::Click)], &[Click(Top(0, 0.1, 0.5))], |a, _| a.selection.first() == a.doc.parts.first().map(|p| &p.id)),
            step(
                &[mark(&[Says("menu-modify"), Says("modify-mirror"), Says("mirror-x")], Say::Click)],
                &[Click(Says("menu-modify")), Click(Says("modify-mirror")), Click(Says("mirror-x"))],
                |a, t| more_parts(a, t) || a.doc != t.doc,
            ),
            read(&[mark(&[Says("menu-modify")], Say::Tell("circle"))]),
        ],
    },
    Lesson {
        key: "holes",
        group: "lessons-modeling",
        icon: icon::SUBTRACT,
        begin: |app| given(app, Shape::Box { size: [80.0, 50.0, 10.0] }, [0.0, 0.0, 0.0]),
        steps: &[
            step(
                &[mark(&[Named("solid"), Says("tool-cylinder")], Say::Twice)],
                &[Click(Named("solid")), Click(Named("solid")), Click(Says("tool-cylinder"))],
                |a, _| a.tool == Tool::Cylinder,
            ),
            step(&[mark(&[Plate(0.0, -50.0)], Say::Click)], &[Click(Plate(0.0, -50.0))], more_parts),
            step(&[mark(&[Handle("move", 1)], Say::Drag)], &[Slide("move", 1, 50.0)], |a, _| a.doc.parts.get(1).is_some_and(|p| p.transform.pos[1].abs() < 20.0)),
            step(&[mark(&[Named("place-z")], Say::Adjust)], &[Set(Named("place-z"), "-5")], |a, _| a.doc.parts.get(1).is_some_and(|p| p.transform.pos[2] < 0.0)),
            step(&[mark(&[Top(0, 0.1, 0.5)], Say::Click)], &[Click(Top(0, 0.1, 0.5))], |a, _| a.selection.first() == a.doc.parts.first().map(|p| &p.id)),
            step(&[mark(&[Top(1, 0.3, 0.3)], Say::CtrlClick)], &[Add(Top(1, 0.3, 0.3))], |a, _| a.selection.len() > 1),
            step(
                &[mark(&[Says("tools-combine"), Says("bool-subtract")], Say::Click)],
                &[Click(Says("tools-combine")), Click(Says("bool-subtract"))],
                |a, t| a.doc.parts.len() < t.doc.parts.len() || reshaped(a, t),
            ),
            step(&[mark(&[Named("piece")], Say::Click)], &[Click(Named("piece"))], |a, _| crate::pieces::chosen(a).is_some()),
            step(
                &[mark(&[Named("label-diameter")], Say::Adjust), mark(&[Handle("move", 0)], Say::Tell("move"))],
                &[Set(Named("label-diameter"), "12")],
                reshaped,
            ),
            read(&[mark(&[Says("tools-combine")], Say::Tell("apart"))]),
        ],
    },
    Lesson {
        key: "edit",
        group: "lessons-modeling",
        icon: icon::POLYGON,
        begin: |app| {
            given(app, Shape::Box { size: [50.0, 36.0, 14.0] }, [0.0, 0.0, 0.0]);
            app.selection = app.doc.parts.iter().map(|p| p.id).collect();
        },
        steps: &[
            step(&[mark(&[Says("menu-modify"), Says("mode-edit")], Say::Click)], &[Click(Says("menu-modify")), Click(Says("mode-edit"))], |a, _| a.mode == Mode::Edit),
            step(
                &[mark(&[Says("edit-faces")], Say::Click), mark(&[Says("edit-points")], Say::Tell("points")), mark(&[Says("edit-edges")], Say::Tell("edges"))],
                &[Click(Says("edit-faces"))],
                |a, _| a.edit.kind == ElementKind::Face,
            ),
            step(&[mark(&[Top(0, 0.3, 0.3)], Say::Click)], &[Click(Top(0, 0.3, 0.3))], |a, _| matches!(a.edit.selected[..], [Element::Face(_)])),
            step(
                &[mark(&[Says("edit-inset")], Say::Adjust), mark(&[Says("edit-distance")], Say::Tell("distance"))],
                &[Set(Says("edit-distance"), "8"), Set(Says("edit-inset"), "6")],
                |a, _| a.edit.inset > 0.0,
            ),
            step(&[mark(&[Says("edit-pull")], Say::Click), mark(&[Says("edit-push")], Say::Tell("push"))], &[Click(Says("edit-pull"))], reshaped),
            step(&[mark(&[Says("edit-edges")], Say::Click)], &[Click(Says("edit-edges"))], |a, _| a.edit.kind == ElementKind::Edge),
            step(&[mark(&[On(0, [0.5, 0.167, 1.0])], Say::Click)], &[Click(On(0, [0.5, 0.167, 1.0]))], |a, _| matches!(a.edit.selected[..], [Element::Edge(_)])),
            step(&[mark(&[Says("edit-size")], Say::Adjust), mark(&[Says("edit-run")], Say::Tell("run"))], &[Set(Says("edit-size"), "3")], |a, t| a.edit.size != t.edit.size),
            step(&[mark(&[Says("edit-fillet")], Say::Click), mark(&[Says("edit-chamfer")], Say::Tell("chamfer"))], &[Click(Says("edit-fillet"))], reshaped),
            step(&[mark(&[Says("edit-back")], Say::Click)], &[Click(Says("edit-back"))], |a, _| a.mode == Mode::Object),
            read(&[]),
        ],
    },
    Lesson {
        key: "pen",
        group: "lessons-modeling",
        icon: icon::PEN_NIB,
        begin: |_| {},
        steps: &[
            step(&[mark(&[Named("draw")], Say::Click)], &[Click(Named("draw"))], |a, _| a.tool == Tool::Pen),
            step(
                &[mark(&[Plate(-50.0, -20.0)], Say::Click), mark(&[Plate(0.0, -20.0)], Say::Tell("second"))],
                &[Click(Plate(-50.0, -20.0)), Click(Plate(0.0, -20.0))],
                |a, _| matches!(&a.draft, Draft::Points { pts, .. } if pts.len() > 1),
            ),
            step(
                &[mark(&[Plate(30.0, 5.0)], Say::Drag)],
                &[Drag(Plate(30.0, 5.0), Plate(30.0, 25.0))],
                |a, _| matches!(&a.draft, Draft::Points { pts, .. } if pts.len() > 2),
            ),
            step(&[mark(&[Plate(30.0, 45.0)], Say::Click)], &[Click(Plate(30.0, 45.0)), Press(Key::Enter)], |a, _| a.draft == Draft::None && path(a).is_some()),
            step(
                &[mark(&[Says("path-round")], Say::Click), mark(&[Says("path-star")], Say::Tell("others"))],
                &[Click(Says("path-round"))],
                |a, _| path(a).is_some_and(|p| matches!(p.section, Section::Round)),
            ),
            step(
                &[mark(&[Named("label-width")], Say::Adjust), mark(&[Named("label-height")], Say::Tell("height"))],
                &[Set(Named("label-width"), "14"), Set(Named("label-height"), "14")],
                |a, t| path(a).zip(path_then(t)).is_some_and(|(a, b)| a.width != b.width && a.height != b.height),
            ),
            step(&[mark(&[Named("fill-hollow")], Say::Click)], &[Click(Named("fill-hollow"))], |a, _| wall(&a.doc).is_some()),
            step(&[mark(&[Point(-50.0, -20.0, 7.0)], Say::Drag)], &[Drag(Point(-50.0, -20.0, 7.0), Point(-50.0, 15.0, 7.0))], reshaped),
            read(&[mark(&[Says("path-slice")], Say::Tell("slice"))]),
        ],
    },
];
