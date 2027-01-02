//! Lessons about text.

use super::*;

/// What a text looks like: its rounding, its bend.
fn style(app: &App) -> Option<&gp_kernel::text::TextStyle> {
    style_in(&app.doc)
}

fn style_in(doc: &gp_kernel::scene::Document) -> Option<&gp_kernel::text::TextStyle> {
    doc.parts.iter().find_map(|p| if let Shape::Text { style, .. } = &p.shape { Some(style) } else { None })
}

fn height(app: &App, part: usize) -> Option<f64> {
    app.doc.parts.get(part).map(|p| p.transform.pos[2])
}

pub static LESSONS: [Lesson; 3] = [
    Lesson {
        key: "text",
        group: "lessons-text",
        icon: icon::TEXT_T,
        begin: |app| {
            let size = [90.0, 30.0, 4.0];
            app.doc.add(Shape::Box { size }, Fill::Solid, Transform::at([0.0, 0.0, 0.0]));
        },
        steps: &[
            read(&[mark(&[Top(0, 0.5, 0.5)], Say::Tell("plate"))]),
            step(&[mark(&[Named("text")], Say::Click)], &[Click(Named("text"))], |a, _| a.tool == Tool::Text),
            step(
                &[
                    mark(&[Named("text"), Named("text-words")], Say::Type),
                    mark(&[Says("label-size")], Say::Tell("size")),
                    mark(&[Says("label-text-thickness")], Say::Tell("thickness")),
                ],
                &[Write(Named("text-words"), "ROBOT")],
                |a, t| a.settings.params.text != t.params.text && !a.settings.params.text.trim().is_empty(),
            ),
            step(&[mark(&[Named("text"), Top(0, 0.5, 0.5)], Say::Click)], &[Click(Top(0, 0.5, 0.5))], more_parts),
            step(&[mark(&[Top(0, 0.1, 0.9)], Say::CtrlClick)], &[Add(Top(0, 0.1, 0.9))], |a, _| a.selection.len() > 1),
            step(
                &[mark(&[Says("menu-modify"), Says("bool-union")], Say::Click)],
                &[Click(Says("menu-modify")), Click(Says("bool-union"))],
                |a, t| a.doc.parts.len() != t.doc.parts.len() || a.doc.parts.iter().zip(&t.doc.parts).any(|(a, b)| a.shape != b.shape || a.visible != b.visible),
            ),
            read(&[mark(&[Named("flow-materials")], Say::Tell("colours"))]),
        ],
    },
    Lesson {
        key: "engrave",
        group: "lessons-text",
        icon: icon::STAMP,
        begin: |app| given(app, Shape::Box { size: [90.0, 34.0, 6.0] }, [0.0, 0.0, 0.0]),
        steps: &[
            step(
                &[mark(&[Named("text"), Named("text-words")], Say::Type), mark(&[Says("label-size")], Say::Tell("size"))],
                &[Click(Named("text")), Write(Named("text-words"), "HELLO")],
                |a, t| a.tool == Tool::Text && a.settings.params.text != t.params.text && !a.settings.params.text.trim().is_empty(),
            ),
            step(&[mark(&[Top(0, 0.5, 0.5)], Say::Click)], &[Click(Top(0, 0.5, 0.5))], more_parts),
            step(&[mark(&[Named("place-z")], Say::Adjust)], &[Set(Named("place-z"), "5")], |a, _| height(a, 1).is_some_and(|z| z < 6.0)),
            step(&[mark(&[Top(0, 0.1, 0.9)], Say::Click)], &[Click(Top(0, 0.1, 0.9))], |a, _| a.selection.first() == a.doc.parts.first().map(|p| &p.id)),
            step(&[mark(&[Top(1, 0.03, 0.5)], Say::CtrlClick)], &[Add(Top(1, 0.03, 0.5))], |a, _| a.selection.len() > 1),
            step(
                &[mark(&[Says("tools-combine"), Says("bool-subtract")], Say::Click)],
                &[Click(Says("tools-combine")), Click(Says("bool-subtract"))],
                |a, t| a.doc.parts.len() < t.doc.parts.len() || reshaped(a, t),
            ),
            read(&[mark(&[Named("piece")], Say::Tell("again"))]),
        ],
    },
    Lesson {
        key: "arch",
        group: "lessons-text",
        icon: icon::TEXT_AA,
        begin: |_| {},
        steps: &[
            step(
                &[mark(&[Named("text"), Named("text-words")], Say::Type)],
                &[Click(Named("text")), Write(Named("text-words"), "WELCOME")],
                |a, t| a.tool == Tool::Text && a.settings.params.text != t.params.text && !a.settings.params.text.trim().is_empty(),
            ),
            step(&[mark(&[Plate(0.0, 0.0)], Say::Click)], &[Click(Plate(0.0, 0.0))], more_parts),
            step(
                &[mark(&[Says("label-text-round")], Say::Adjust), mark(&[Says("label-text-bevel")], Say::Tell("bevel")), mark(&[Says("label-text-weight")], Say::Tell("weight"))],
                &[Set(Says("label-text-round"), "1")],
                |a, t| style(a).map(|s| s.round) != style_in(&t.doc).map(|s| s.round),
            ),
            step(
                &[mark(&[Named("text-bend-z")], Say::Adjust), mark(&[Named("text-bend-y")], Say::Tell("wrap"))],
                &[Set(Named("text-bend-z"), "120")],
                |a, t| style(a).map(|s| s.bend) != style_in(&t.doc).map(|s| s.bend),
            ),
            step(
                &[mark(&[Named("turn-x")], Say::Adjust)],
                &[Set(Named("turn-x"), "90")],
                |a, t| a.doc.parts.first().map(|p| p.transform.rot_deg) != t.doc.parts.first().map(|p| p.transform.rot_deg),
            ),
            read(&[mark(&[Says("label-text-thickness")], Say::Tell("foot"))]),
        ],
    },
];
