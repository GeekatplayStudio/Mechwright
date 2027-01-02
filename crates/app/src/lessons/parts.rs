//! Lessons about what the Library makes ready for use.

use super::*;

/// Into the Library, a group of it, and one thing there.
macro_rules! from_library {
    ($group:literal, $key:literal) => {
        step(
            &[mark(&[Says("tools-library"), Says($group), Says($key)], Say::Click)],
            &[Click(Says("tools-library")), Click(Says($group)), Click(Says($key))],
            |a, _| form_is(a, $key),
        )
    };
}
pub(super) use from_library;

fn board(app: &App) -> Option<&crate::library::DeviceDialog> {
    match app.form.as_ref().map(|f| &f.body) {
        Some(crate::forms::Body::Board(d)) => Some(d),
        _ => None,
    }
}

fn bolt(app: &App) -> Option<&gp_kernel::fasteners::FastenerSpec> {
    match app.form.as_ref().map(|f| &f.body) {
        Some(crate::forms::Body::Fastener(f)) => Some(f),
        _ => None,
    }
}

pub static LESSONS: [Lesson; 5] = [
    Lesson {
        key: "box",
        group: "lessons-parts",
        icon: icon::PACKAGE,
        begin: |_| {},
        steps: &[
            from_library!("library-containers", "add-box-lid"),
            step(
                &[
                    mark(&[Says("label-width")], Say::Adjust),
                    mark(&[Says("label-wall")], Say::Tell("wall")),
                    mark(&[Says("form-lid-gap")], Say::Tell("gap")),
                ],
                &[Set(Says("label-width"), "80")],
                |a, _| value(a, "width").is_some_and(|w| w != 60.0),
            ),
            step(&[mark(&[Named("form-do")], Say::Click)], &[Click(Named("form-do"))], more_parts),
            step(
                &[mark(&[Says("modify-made")], Say::Click), mark(&[On(0, [0.5, 0.0, 0.5])], Say::Tell("box")), mark(&[Top(1, 0.5, 0.5)], Say::Tell("lid"))],
                &[Click(Says("modify-made"))],
                |a, _| a.form.is_some(),
            ),
            step(
                &[mark(&[Says("label-height")], Say::Adjust), mark(&[Named("form-do")], Say::Tell("again"))],
                &[Set(Says("label-height"), "40"), Click(Named("form-do"))],
                reshaped,
            ),
            read(&[mark(&[Named("text")], Say::Tell("name"))]),
        ],
    },
    Lesson {
        key: "board",
        group: "lessons-parts",
        icon: icon::CPU,
        begin: |_| {},
        steps: &[
            from_library!("library-boards", "add-device"),
            step(
                &[mark(&[Says("device-search")], Say::Type), mark(&[Words("Raspberry Pi 5")], Say::Click)],
                &[Click(Says("device-search")), Type("raspberry pi 5"), Click(Words("Raspberry Pi 5"))],
                |a, _| board(a).is_some_and(|d| d.picked.is_some()),
            ),
            step(
                &[mark(&[Says("device-lid-screws")], Say::Click), mark(&[Says("label-wall")], Say::Tell("wall")), mark(&[Says("device-another")], Say::Tell("another"))],
                &[Click(Says("device-lid-screws"))],
                |a, _| board(a).is_some_and(|d| d.screwed()),
            ),
            step(&[mark(&[Named("form-do")], Say::Click)], &[Do::Rest(1.0), Click(Named("form-do"))], more_parts),
            read(&[mark(&[On(0, [0.5, 0.0, 0.5])], Say::Tell("base")), mark(&[Top(1, 0.5, 0.5)], Say::Tell("lid"))]),
            read(&[mark(&[Named("flow-print")], Say::Tell("print"))]),
        ],
    },
    Lesson {
        key: "screw",
        group: "lessons-parts",
        icon: icon::NUT,
        begin: |app| given(app, Shape::Box { size: [50.0, 40.0, 12.0] }, [0.0, 0.0, 0.0]),
        steps: &[
            step(&[mark(&[Top(0, 0.3, 0.5)], Say::Click)], &[Click(Top(0, 0.3, 0.5))], |a, _| a.selection.len() == 1),
            from_library!("library-fasteners", "add-bolt"),
            step(
                &[mark(&[Named("bolt-size"), Words("M6")], Say::Click)],
                &[Click(Named("bolt-size")), Click(Words("M6"))],
                |a, _| bolt(a).is_some_and(|s| s.size.name() != "M3"),
            ),
            step(
                &[mark(&[Says("label-length")], Say::Adjust), mark(&[Says("fastener-real-thread")], Say::Tell("thread"))],
                &[Set(Says("label-length"), "20")],
                |a, _| bolt(a).is_some_and(|s| matches!(s.kind, gp_kernel::fasteners::FastenerKind::Bolt { length, .. } if length > 12.0)),
            ),
            step(&[mark(&[Named("form-do")], Say::Click)], &[Click(Named("form-do"))], more_parts),
            step(
                &[mark(&[Says("bolt-cut-clearance")], Say::Click), mark(&[Says("bolt-cut-thread")], Say::Tell("thread"))],
                &[Click(Says("bolt-cut-clearance"))],
                reshaped,
            ),
            step(&[mark(&[Handle("move", 2)], Say::Drag)], &[Slide("move", 2, 25.0)], |a, t| moved(a, t, 0, 2) || moved(a, t, 1, 2)),
            read(&[mark(&[Says("tools-library")], Say::Tell("more"))]),
        ],
    },
    Lesson {
        key: "snap",
        group: "lessons-parts",
        icon: icon::PAPERCLIP,
        begin: |_| {},
        steps: &[
            read(&[]),
            from_library!("library-slides", "add-snap-hook"),
            step(
                &[mark(&[Says("form-hook-depth")], Say::Adjust)],
                &[Set(Says("form-hook-depth"), "2.5")],
                |a, _| value(a, "depth").is_some_and(|d| d >= 2.0),
            ),
            step(
                &[mark(&[Says("form-arm")], Say::Adjust), mark(&[Says("form-arm-thickness")], Say::Tell("thin"))],
                &[Set(Says("form-arm"), "40")],
                |a, _| value(a, "length").is_some_and(|d| d >= 30.0),
            ),
            step(&[mark(&[Named("form-do")], Say::Click)], &[Do::Rest(1.0), Click(Named("form-do"))], more_parts),
            read(&[mark(&[On(0, [0.1, 0.5, 1.0])], Say::Tell("block")), mark(&[On(0, [0.95, 0.5, 1.0])], Say::Tell("hook"))]),
        ],
    },
    Lesson {
        key: "spring",
        group: "lessons-parts",
        icon: icon::WAVE_SINE,
        begin: |_| {},
        steps: &[
            from_library!("library-springs", "add-coil-spring"),
            step(
                &[mark(&[Says("form-wire")], Say::Adjust), mark(&[Says("form-turns")], Say::Tell("turns")), mark(&[Says("form-movement")], Say::Tell("way"))],
                &[Set(Says("form-wire"), "2")],
                |a, _| value(a, "wire").is_some_and(|w| w != 2.4),
            ),
            step(
                &[mark(&[Says("form-free-length")], Say::Adjust)],
                &[Set(Says("form-free-length"), "55")],
                |a, _| value(a, "length").is_some_and(|w| w != 45.0),
            ),
            step(&[mark(&[Named("form-do")], Say::Click)], &[Do::Rest(1.0), Click(Named("form-do"))], more_parts),
            read(&[mark(&[Says("modify-made")], Say::Tell("change")), mark(&[Says("tools-library")], Say::Tell("job"))]),
        ],
    },
];
