//! What the lessons teach: for each step what is pointed at, what the hand
//! does, and how it is seen that the step is done. The words are in the
//! locales, by the key of the lesson and the number of the step:
//! `lesson-gears`, `lesson-gears-about`, `lesson-gears-3`,
//! `lesson-gears-3-text`, and for an explanation at an arrow
//! `lesson-gears-3-module`.

use eframe::egui::Key;
use egui_phosphor::regular as icon;
use gp_kernel::edit::{Element, ElementKind};
use gp_kernel::paths::Section;
use gp_kernel::profile::Profile;
use gp_kernel::shape::{Fill, Shape, Transform};

use crate::app::{App, Draft, Mode, Tool};
use crate::tutor::Do::{Add, Click, Drag, Nudge, Press, Pull, Set, Slide, Type, Write};
use crate::tutor::Spot::{Handle, Named, On, Plate, Point, Ring, Says, Top};
use crate::tutor::{Do, Spot, Then};

/// What an arrow says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Say {
    Click,
    CtrlClick,
    Adjust,
    Type,
    Drag,
    AltDrag,
    /// Click the same place twice, without hurry.
    Twice,
    /// An explanation: the last part of its locale key.
    Tell(&'static str),
}

pub struct Mark {
    /// What the arrow points at: the last of these that is in sight.
    pub at: &'static [Spot],
    pub say: Say,
}

pub struct Step {
    pub marks: &'static [Mark],
    pub acts: &'static [Do],
    /// How it is seen that the step is done, by how things are now and how
    /// they were when it began. None: it is only read.
    pub until: Option<fn(&App, &Then) -> bool>,
}

pub struct Lesson {
    pub key: &'static str,
    pub group: &'static str,
    pub icon: &'static str,
    /// Puts into its project what the lesson begins with.
    pub begin: fn(&mut App),
    pub steps: &'static [Step],
}

impl Lesson {
    /// The locale keys of everything that is read in a step.
    pub fn texts(&self, at: usize) -> Vec<String> {
        let step = format!("lesson-{}-{}", self.key, at + 1);
        let tells = self.steps[at].marks.iter().filter_map(|m| if let Say::Tell(what) = m.say { Some(format!("{step}-{what}")) } else { None });
        [step.clone(), format!("{step}-text")].into_iter().chain(tells).collect()
    }
}

const fn mark(at: &'static [Spot], say: Say) -> Mark {
    Mark { at, say }
}

const fn read(marks: &'static [Mark]) -> Step {
    Step { marks, acts: &[], until: None }
}

const fn step(marks: &'static [Mark], acts: &'static [Do], until: fn(&App, &Then) -> bool) -> Step {
    Step { marks, acts, until: Some(until) }
}

fn more_parts(app: &App, then: &Then) -> bool {
    app.doc.parts.len() > then.doc.parts.len()
}

fn form_is(app: &App, key: &str) -> bool {
    app.form.as_ref().is_some_and(|f| f.key == key)
}

fn wall(doc: &gp_kernel::scene::Document) -> Option<f64> {
    doc.parts.first().and_then(|p| if let Fill::Shell { wall, .. } = p.fill { Some(wall) } else { None })
}

fn teeth(app: &App) -> Option<u32> {
    match app.form.as_ref().map(|f| &f.body) {
        Some(crate::forms::Body::Gear(d)) => Some(d.spec.teeth),
        _ => None,
    }
}

/// The place of a part has changed along an axis.
fn moved(app: &App, then: &Then, part: usize, axis: usize) -> bool {
    let at = |doc: &gp_kernel::scene::Document| doc.parts.get(part).map(|p| p.transform.pos[axis]);
    at(&app.doc) != at(&then.doc)
}

fn reshaped(app: &App, then: &Then) -> bool {
    app.doc.parts.iter().zip(&then.doc.parts).any(|(a, b)| a.shape != b.shape || a.fill != b.fill || a.form != b.form)
}

/// A part of a lesson that is there from its beginning.
fn given(app: &mut App, shape: Shape, at: [f64; 3]) {
    app.doc.add(shape, Fill::Solid, Transform::at(at));
}

/// The path of the lesson about the pen.
fn path(app: &App) -> Option<&gp_kernel::paths::PathShape> {
    path_in(&app.doc)
}

fn path_then(then: &Then) -> Option<&gp_kernel::paths::PathShape> {
    path_in(&then.doc)
}

fn path_in(doc: &gp_kernel::scene::Document) -> Option<&gp_kernel::paths::PathShape> {
    doc.parts.iter().find_map(|p| if let Shape::Path(path) = &p.shape { Some(path) } else { None })
}

/// The groups in the order of the list.
pub const GROUPS: [&str; 3] = ["lessons-start", "lessons-modeling", "lessons-mechanisms"];

static LESSONS: [Lesson; 8] = [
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
    Lesson {
        key: "text",
        group: "lessons-modeling",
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
];

pub fn by_key(key: &str) -> Option<&'static Lesson> {
    LESSONS.iter().find(|l| l.key == key)
}

pub fn all() -> impl Iterator<Item = &'static Lesson> {
    LESSONS.iter()
}
