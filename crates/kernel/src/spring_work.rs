//! Springs at work: which joint a spring pushes, how far it is loaded when
//! the joint stands somewhere, and the spring drawn as it is then.

use glam::{DMat4, DVec3};
use serde::{Deserialize, Serialize};

use crate::scene::{Document, Id, JointKind};
use crate::shape::Shape;
use crate::springs::{SpringKind, SpringSpec, Stuff};
use crate::{KernelError, Result};

/// A spring that acts on a joint.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpringWork {
    pub id: Id,
    pub joint: Id,
    /// The part that is the spring. None for one that was drawn by hand,
    /// or is only known by its numbers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<Id>,
    /// Without a part: N·mm per degree on a hinge, N per mm on a slider.
    #[serde(default, skip_serializing_if = "crate::fits::is_zero")]
    pub rate: f64,
    /// Without a part: how far it can be moved; 0 when that is not known.
    #[serde(default, skip_serializing_if = "crate::fits::is_zero")]
    pub most: f64,
    /// How far it is moved while the joint is at 0, mm or degrees.
    #[serde(default, skip_serializing_if = "crate::fits::is_zero")]
    pub loaded: f64,
    /// Movement of the spring for a movement of the joint by one; below 0
    /// when it is let go as the joint counts up.
    pub gain: f64,
    /// Room that a spring drawn by hand takes around the axis of the joint:
    /// its diameter, and from where to where along the axis, seen from the
    /// joint's origin and counted upwards (or to the right, or back).
    /// What overlaps in there is the spring, which bends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<[f64; 3]>,
}

fn bad<T>(s: impl Into<String>) -> Result<T> {
    Err(KernelError::InvalidDimension(s.into()))
}

impl SpringWork {
    /// How far the spring is moved when the joint is at `value`.
    pub fn moved(&self, value: f64) -> f64 {
        self.loaded + self.gain * value
    }

    /// Whether a point is in the room of a spring drawn by hand.
    pub fn takes(&self, joint: &crate::scene::Joint, point: DVec3) -> bool {
        let Some([across, from, to]) = self.room else { return false };
        let axis = DVec3::from_array(joint.axis).normalize_or(DVec3::Z);
        let most = if axis.z.abs() > 0.5 { axis.z } else if axis.x.abs() >= axis.y.abs() { axis.x } else { axis.y };
        let axis = axis * most.signum();
        let v = point - DVec3::from_array(joint.origin);
        let along = v.dot(axis);
        (from.min(to) - 0.05..=from.max(to) + 0.05).contains(&along) && (v - axis * along).length() <= across / 2.0 + 0.05
    }

    /// Where the joint has to be for the spring to be moved this far.
    pub fn value_at(&self, moved: f64) -> f64 {
        (moved - self.loaded) / self.gain
    }
}

/// Everything about a spring at work that a calculation needs.
pub struct Known {
    pub work: SpringWork,
    spec: Option<(SpringSpec, Stuff)>,
    twists: bool,
    /// Movement at which it is closed, or its given end.
    pub closed: f64,
    /// Movement at which it breaks or stays bent.
    pub limit: f64,
    /// Distance from the axis to the pin that holds it, mm; 0 when it does
    /// not pull the shaft aside.
    pub pin: f64,
}

impl Known {
    pub fn of(doc: &Document, work: &SpringWork) -> Option<Known> {
        let joint = doc.joints.iter().find(|j| j.id == work.joint)?;
        let Some(id) = work.part else {
            let most = if work.most > 0.0 { work.most } else { f64::INFINITY };
            let pin = work.room.filter(|_| joint.kind == JointKind::Hinge).map_or(0.0, |r| r[0] / 2.0);
            return Some(Known { work: work.clone(), spec: None, twists: joint.kind == JointKind::Hinge, closed: most, limit: most, pin });
        };
        let part = doc.part(id)?;
        let Shape::Spring(spec) = &part.shape else { return None };
        let stuff = spec.stuff(part.material.as_deref()).ok()?;
        let a = spec.answer(&stuff);
        let pin = if spec.kind == SpringKind::Clock { spec.diameter / 2.0 } else { 0.0 };
        Some(Known { work: work.clone(), twists: spec.kind.twists(), closed: a.touches_at.unwrap_or(f64::INFINITY), limit: a.travel_at_limit, pin, spec: Some((spec.clone(), stuff)) })
    }

    /// Whether the spring is counted in degrees.
    pub fn twists(&self) -> bool {
        self.twists
    }

    /// N, or N·mm when it is twisted. One that is twisted is held at both
    /// ends and pulls back when it is turned past free; one that is pushed
    /// or pulled only comes loose.
    pub fn load(&self, moved: f64) -> f64 {
        if moved < 0.0 && self.twists {
            return -self.load(-moved);
        }
        match &self.spec {
            Some((spec, stuff)) => spec.load_at(moved, stuff),
            None => self.work.rate * moved.max(0.0),
        }
    }

    /// What it gives the joint for each degree or mm the joint counts up,
    /// N·mm of work.
    pub fn push(&self, value: f64) -> f64 {
        let unit = if self.twists { 1.0_f64.to_radians() } else { 1.0 };
        -self.load(self.work.moved(value)) * self.work.gain * unit
    }
}

/// Of a spring as it is made: the point where its moving end is, and the
/// way that end goes when the spring is loaded (for a twisted one, the axis
/// it is turned about).
fn working_end(spec: &SpringSpec, stuff: &Stuff) -> (DVec3, DVec3) {
    let long = spec.answer(stuff).overall.unwrap_or(0.0);
    match spec.kind {
        SpringKind::Coil | SpringKind::Disc | SpringKind::Wave => (DVec3::Z * long, -DVec3::Z),
        SpringKind::Pull => (DVec3::Z * long, DVec3::Z),
        SpringKind::Torsion | SpringKind::Clock => (DVec3::ZERO, DVec3::Z),
        SpringKind::Leaf => (DVec3::new(spec.length / 2.0 + 4.0, 0.0, spec.width / 2.0), DVec3::Y),
        SpringKind::Arch => (DVec3::new(0.0, spec.rise / 2.0, spec.width / 2.0), -DVec3::Y),
        SpringKind::Zigzag => (DVec3::new(0.0, spec.length / 2.0, spec.width / 2.0), -DVec3::Y),
    }
}

impl Document {
    /// How a spring part moves with a joint, worked out from where both
    /// are: its movement for each degree or mm of the joint. The end the
    /// spring is made from stays with the part it is attached to.
    pub fn spring_gain(&self, spring: Id, joint: Id) -> Result<f64> {
        let (Some(part), Some(j)) = (self.part(spring), self.joints.iter().find(|j| j.id == joint)) else { return bad("there is no such spring or joint") };
        let Shape::Spring(spec) = &part.shape else { return bad("that part is not a spring") };
        let stuff = spec.stuff(part.material.as_deref())?;
        let (end, way) = working_end(spec, &stuff);
        // Both are described in the rest position.
        let m: DMat4 = part.transform.matrix();
        let (end, way) = (m.transform_point3(end), m.transform_vector3(way));
        let axis = DVec3::from_array(j.axis).normalize_or(DVec3::Z);
        // A spring that rides along has its other end held by what stays.
        let rides = spring == j.part || self.descendants(j.part).contains(&spring);
        let side = if rides { -1.0 } else { 1.0 };
        let gain = match (j.kind, spec.kind.twists()) {
            (JointKind::Hinge, true) | (JointKind::Slider, false) => {
                let along = axis.dot(way);
                if along.abs() < 0.7 {
                    return bad(if spec.kind.twists() { "the axis of the spring does not lie along the axis of the joint: turn the spring" } else { "the spring does not push along the joint: turn the spring" });
                }
                along.signum()
            }
            (JointKind::Hinge, false) => {
                let gain = axis.cross(end - DVec3::from_array(j.origin)).dot(way).to_radians();
                if gain.abs() < 0.005 {
                    return bad("the spring pushes straight at the axis of the hinge and does not turn it: move it aside or turn it");
                }
                gain
            }
            (JointKind::Slider, true) => return bad("a spring that is twisted works on a hinge, not on a slider"),
        };
        Ok(side * gain)
    }

    /// Forget springs whose joint or part is gone.
    pub fn tidy_springs(&mut self) {
        let (joints, parts) = (&self.joints, &self.parts);
        self.springs.retain(|s| joints.iter().any(|j| j.id == s.joint) && s.part.is_none_or(|id| parts.iter().any(|p| p.id == id && matches!(p.shape, Shape::Spring(_)))));
        // One that nothing moves any more is free.
        let springs = &self.springs;
        for part in self.parts.iter_mut().filter(|p| !springs.iter().any(|s| s.part == Some(p.id))) {
            if let Shape::Spring(spec) = &mut part.shape {
                spec.moved = 0.0;
            }
        }
    }

    /// Draw every spring at work as it is where its joint stands now.
    pub(crate) fn bend_springs(&mut self) {
        for work in &self.springs {
            let Some(value) = self.joints.iter().find(|j| j.id == work.joint).map(|j| j.value) else { continue };
            let Some(part) = work.part.and_then(|id| self.parts.iter_mut().find(|p| p.id == id)) else { continue };
            let Shape::Spring(spec) = &mut part.shape else { continue };
            let Ok(stuff) = spec.stuff(part.material.as_deref()) else { continue };
            let moved = spec.drawn(work.moved(value), &stuff);
            if spec.moved != moved {
                spec.moved = moved;
            }
        }
    }
}
