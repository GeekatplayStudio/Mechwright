//! Lessons about things that turn and move.

use super::parts::from_library;
use super::*;

/// Into the step Test, and let it run.
const PLAY: Step = step(&[mark(&[Named("flow-test"), Says("motion-play")], Say::Click)], &[Click(Named("flow-test")), Click(Says("motion-play"))], |a, _| a.playing);

pub(super) fn tool(app: &mut App, name: &str, args: serde_json::Value) {
    let _ = app.run_command(name, args);
    app.selection.clear();
}

pub static LESSONS: [Lesson; 6] = [
    Lesson {
        key: "gears",
        group: "lessons-mechanisms",
        icon: icon::GEAR,
        begin: |_| {},
        steps: &[
            read(&[]),
            step(&[mark(&[Says("tools-library")], Say::Click)], &[Click(Says("tools-library"))], |a, _| a.library.open || form_is(a, "add-gear")),
            step(&[mark(&[Says("library-gears"), Says("add-gear")], Say::Click)], &[Click(Says("library-gears")), Click(Says("add-gear"))], |a, _| form_is(a, "add-gear")),
            step(
                &[
                    mark(&[Says("gear-teeth")], Say::Adjust),
                    mark(&[Says("gear-module")], Say::Tell("module")),
                    mark(&[Says("gear-mate-teeth")], Say::Tell("mate")),
                ],
                &[Set(Says("gear-teeth"), "16")],
                |a, _| teeth(a).is_some_and(|n| n != 20),
            ),
            step(&[mark(&[Says("gear-add-pair")], Say::Click)], &[Click(Says("gear-add-pair"))], more_parts),
            step(&[mark(&[Named("flow-test"), Says("motion-play")], Say::Click)], &[Click(Named("flow-test")), Click(Says("motion-play"))], |a, _| a.playing),
            step(
                &[
                    mark(&[Says("motion-pause")], Say::Click),
                    mark(&[Top(0, 0.5, 0.5)], Say::Tell("small")),
                    mark(&[Top(1, 0.5, 0.5)], Say::Tell("large")),
                ],
                &[Do::Rest(3.0), Click(Says("motion-pause"))],
                |a, _| !a.playing,
            ),
            step(
                &[mark(&[Top(0, 0.5, 0.5), Named("flow-build"), Says("modify-mount-gears")], Say::Click)],
                &[Click(Named("flow-build")), Click(Says("modify-mount-gears"))],
                |a, _| form_is(a, "modify-mount-gears"),
            ),
            step(
                &[
                    mark(&[Says("do-mount-gears")], Say::Click),
                    mark(&[Says("form-pins")], Say::Tell("pins")),
                    mark(&[Says("form-caps")], Say::Tell("caps")),
                ],
                &[Do::Rest(1.5), Click(Says("do-mount-gears"))],
                more_parts,
            ),
            step(&[mark(&[Named("flow-test"), Says("motion-play")], Say::Click)], &[Click(Named("flow-test")), Click(Says("motion-play"))], |a, _| a.playing),
            read(&[mark(&[Says("menu-print")], Say::Tell("print"))]),
        ],
    },
    Lesson {
        key: "match",
        group: "lessons-mechanisms",
        icon: icon::HANDSHAKE,
        begin: |app| {
            tool(app, "add_gear", serde_json::json!({ "module": 2, "teeth": 18, "thickness": 8, "bore": 5, "position": [-30, 0, 0] }));
            tool(app, "add_gear", serde_json::json!({ "module": 1.5, "teeth": 36, "thickness": 8, "bore": 5, "position": [25, 10, 0] }));
        },
        steps: &[
            read(&[mark(&[Top(0, 0.5, 0.75)], Say::Tell("large")), mark(&[Top(1, 0.5, 0.75)], Say::Tell("fine"))]),
            step(&[mark(&[Top(0, 0.5, 0.75)], Say::Click)], &[Click(Top(0, 0.5, 0.75))], |a, _| a.selection.first() == a.doc.parts.first().map(|p| &p.id)),
            step(&[mark(&[Top(1, 0.5, 0.75)], Say::CtrlClick)], &[Add(Top(1, 0.5, 0.75))], |a, _| a.selection.len() > 1),
            step(&[mark(&[Says("modify-match-gears")], Say::Click)], &[Click(Says("modify-match-gears"))], |a, _| form_is(a, "modify-match-gears")),
            step(&[mark(&[Named("form-do")], Say::Click)], &[Do::Rest(2.0), Click(Named("form-do"))], reshaped),
            PLAY,
            read(&[mark(&[Says("motion-pause")], Say::Tell("pause")), mark(&[Top(1, 0.5, 0.75)], Say::Tell("moved"))]),
        ],
    },
    Lesson {
        key: "belt",
        group: "lessons-mechanisms",
        icon: icon::LINK,
        begin: |_| {},
        steps: &[
            from_library!("library-drives", "add-belt-drive"),
            step(
                &[mark(&[Says("form-driven-teeth")], Say::Adjust), mark(&[Says("form-belt")], Say::Tell("belt")), mark(&[Says("form-shaft-distance")], Say::Tell("apart"))],
                &[Set(Says("form-driven-teeth"), "60")],
                |a, _| value(a, "driven_teeth").is_some_and(|n| n != 40.0),
            ),
            step(&[mark(&[Named("form-do")], Say::Click)], &[Do::Rest(1.0), Click(Named("form-do"))], more_parts),
            PLAY,
            step(&[mark(&[Says("motion-pause")], Say::Click)], &[Do::Rest(3.0), Click(Says("motion-pause"))], |a, _| !a.playing),
            step(
                &[mark(&[Named("flow-build"), Says("modify-mount-gears")], Say::Click)],
                &[Click(Named("flow-build")), Click(Says("modify-mount-gears"))],
                |a, _| form_is(a, "modify-mount-gears"),
            ),
            step(&[mark(&[Named("form-do")], Say::Click)], &[Do::Rest(1.5), Click(Named("form-do"))], more_parts),
            read(&[mark(&[Says("tools-library")], Say::Tell("chain"))]),
        ],
    },
    Lesson {
        key: "crank",
        group: "lessons-mechanisms",
        icon: icon::ARROWS_LEFT_RIGHT,
        begin: |_| {},
        steps: &[
            from_library!("library-mechanisms", "add-crank-slider"),
            step(
                &[mark(&[Says("form-crank")], Say::Adjust), mark(&[Says("form-rod")], Say::Tell("rod"))],
                &[Set(Says("form-crank"), "16")],
                |a, _| value(a, "crank").is_some_and(|n| n != 12.0),
            ),
            step(&[mark(&[Named("form-do")], Say::Click)], &[Do::Rest(1.0), Click(Named("form-do"))], more_parts),
            PLAY,
            step(&[mark(&[Says("motion-pause")], Say::Click)], &[Do::Rest(4.0), Click(Says("motion-pause"))], |a, _| !a.playing),
            read(&[mark(&[Says("tools-library")], Say::Tell("others"))]),
        ],
    },
    Lesson {
        key: "cam",
        group: "lessons-mechanisms",
        icon: icon::CIRCLE_DASHED,
        begin: |_| {},
        steps: &[
            from_library!("library-mechanisms", "add-cam"),
            step(
                &[mark(&[Says("form-lift")], Say::Adjust), mark(&[Says("form-lobes")], Say::Tell("lobes"))],
                &[Set(Says("form-lift"), "8")],
                |a, _| value(a, "lift").is_some_and(|n| n != 5.0),
            ),
            step(&[mark(&[Named("form-do")], Say::Click)], &[Do::Rest(1.0), Click(Named("form-do"))], more_parts),
            from_library!("library-mechanisms", "add-cam-follower"),
            step(
                &[mark(&[Named("form-do")], Say::Click), mark(&[Says("form-rides")], Say::Tell("rides"))],
                &[Do::Rest(1.5), Click(Named("form-do"))],
                more_parts,
            ),
            PLAY,
            read(&[mark(&[Says("motion-pause")], Say::Tell("pause"))]),
        ],
    },
    Lesson {
        key: "collide",
        group: "lessons-mechanisms",
        icon: icon::WARNING,
        begin: |app| {
            tool(app, "add_crank_slider", serde_json::json!({ "crank": 12, "rod": 50, "width": 8, "thickness": 4, "pin_diameter": 3 }));
            given(app, Shape::Box { size: [10.0, 10.0, 14.0] }, [0.0, 16.0, 0.0]);
        },
        steps: &[
            read(&[mark(&[On(4, [0.5, 0.5, 1.0])], Say::Tell("block"))]),
            PLAY,
            step(
                &[mark(&[Says("motion-pause")], Say::Click), mark(&[Says("clash-check")], Say::Tell("check"))],
                &[Do::Rest(6.0), Click(Says("motion-pause"))],
                |a, _| !a.playing,
            ),
            step(
                &[mark(&[Named("flow-build"), Top(4, 0.5, 0.5)], Say::Click)],
                &[Click(Named("flow-build")), Click(Top(4, 0.5, 0.5))],
                |a, _| a.selection[..] == [a.doc.parts[4].id],
            ),
            step(&[mark(&[Handle("move", 1)], Say::Drag)], &[Slide("move", 1, 20.0)], |a, t| moved(a, t, 4, 1)),
            PLAY,
            read(&[mark(&[Says("motion-pause")], Say::Tell("pause"))]),
        ],
    },
];
