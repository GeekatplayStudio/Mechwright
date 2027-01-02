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
use crate::tutor::Spot::{Handle, Named, On, Plate, Point, Ring, Says, Top, Words};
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

/// A number in the form that is open.
fn value(app: &App, name: &str) -> Option<f64> {
    match app.form.as_ref().map(|f| &f.body) {
        Some(crate::forms::Body::Fields(_, v)) => v.get(name)?.as_f64(),
        _ => None,
    }
}

/// A word that is chosen in the form that is open.
fn word<'a>(app: &'a App, name: &str) -> Option<&'a str> {
    match app.form.as_ref().map(|f| &f.body) {
        Some(crate::forms::Body::Fields(_, v)) => v.get(name)?.as_str(),
        _ => None,
    }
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
pub const GROUPS: [&str; 7] = ["lessons-start", "lessons-modeling", "lessons-text", "lessons-parts", "lessons-mechanisms", "lessons-testing", "lessons-printing"];

mod mechanisms;
mod modeling;
mod parts;
mod printing;
mod testing;
mod text;

pub fn by_key(key: &str) -> Option<&'static Lesson> {
    all().find(|l| l.key == key)
}

pub fn all() -> impl Iterator<Item = &'static Lesson> {
    modeling::LESSONS.iter().chain(&text::LESSONS).chain(&parts::LESSONS).chain(&mechanisms::LESSONS).chain(&testing::LESSONS).chain(&printing::LESSONS)
}
