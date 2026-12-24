//! The document: parts, the joints that let them move, and the checks that
//! say whether they fit together.

use glam::{DMat4, DQuat, DVec3, EulerRot};
use serde::{Deserialize, Serialize};

use crate::gears::{self, GearSpec};
use crate::mesh::{BoolOp, Solid};
use crate::shape::{Child, Fill, Shape, Transform};
use crate::{KernelError, Result};

pub type Id = u64;

pub const FILE_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub id: Id,
    pub name: String,
    pub shape: Shape,
    pub fill: Fill,
    pub transform: Transform,
    pub color: [u8; 3],
    pub visible: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum JointKind {
    /// Turns about the axis; `value` is in degrees.
    Hinge,
    /// Slides along the axis; `value` is in millimetres.
    Slider,
}

/// Lets one part move relative to the world along a single axis.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Joint {
    pub id: Id,
    pub name: String,
    pub part: Id,
    pub kind: JointKind,
    /// A point on the axis, in world coordinates.
    pub origin: [f64; 3],
    pub axis: [f64; 3],
    pub limited: bool,
    pub min: f64,
    pub max: f64,
    pub value: f64,
}

impl Joint {
    /// The motion this joint applies at its current value.
    pub fn motion(&self) -> DMat4 {
        let axis = DVec3::from_array(self.axis).normalize_or(DVec3::Z);
        let o = DVec3::from_array(self.origin);
        match self.kind {
            JointKind::Hinge => {
                DMat4::from_translation(o)
                    * DMat4::from_quat(DQuat::from_axis_angle(axis, self.value.to_radians()))
                    * DMat4::from_translation(-o)
            }
            JointKind::Slider => DMat4::from_translation(axis * self.value),
        }
    }

    pub fn set(&mut self, v: f64) {
        self.value = if self.limited { v.clamp(self.min.min(self.max), self.max.max(self.min)) } else { v };
    }
}

/// Couples two joints: driven = offset + ratio × driver (gears, racks).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Link {
    pub driver: Id,
    pub driven: Id,
    pub ratio: f64,
    pub offset: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub version: u32,
    pub parts: Vec<Part>,
    pub joints: Vec<Joint>,
    pub links: Vec<Link>,
    pub next_id: Id,
}

impl Default for Document {
    fn default() -> Self {
        Self { version: FILE_VERSION, parts: Vec::new(), joints: Vec::new(), links: Vec::new(), next_id: 1 }
    }
}

/// Colours handed to new parts in turn; muted so the accent stays readable.
const PALETTE: [[u8; 3]; 8] = [
    [185, 190, 198],
    [217, 164, 65],
    [110, 168, 254],
    [76, 195, 138],
    [226, 125, 74],
    [178, 132, 222],
    [96, 196, 204],
    [222, 122, 142],
];

fn to_transform(m: &DMat4) -> Transform {
    let (_, rot, pos) = m.to_scale_rotation_translation();
    let (z, y, x) = rot.to_euler(EulerRot::ZYX);
    let clean = |v: f64| {
        let d = v.to_degrees();
        // Hide float dust like 89.99999999 in the properties panel.
        let r = (d * 1e6).round() / 1e6;
        if r == 0.0 { 0.0 } else { r }
    };
    Transform { pos: pos.to_array(), rot_deg: [clean(x), clean(y), clean(z)] }
}

impl Document {
    fn fresh_id(&mut self) -> Id {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn part(&self, id: Id) -> Option<&Part> {
        self.parts.iter().find(|p| p.id == id)
    }

    pub fn part_mut(&mut self, id: Id) -> Option<&mut Part> {
        self.parts.iter_mut().find(|p| p.id == id)
    }

    /// Add a part, naming it after its kind with a running number.
    pub fn add(&mut self, shape: Shape, fill: Fill, transform: Transform) -> Id {
        let id = self.fresh_id();
        let kind = shape.kind();
        let n = self.parts.iter().filter(|p| p.shape.kind() == kind).count() + 1;
        self.parts.push(Part {
            id,
            name: format!("{kind} {n}"),
            shape,
            fill,
            transform,
            color: PALETTE[(id as usize - 1) % PALETTE.len()],
            visible: true,
        });
        id
    }

    pub fn remove(&mut self, ids: &[Id]) {
        self.parts.retain(|p| !ids.contains(&p.id));
        let gone: Vec<Id> = self.joints.iter().filter(|j| ids.contains(&j.part)).map(|j| j.id).collect();
        self.joints.retain(|j| !gone.contains(&j.id));
        self.links.retain(|l| !gone.contains(&l.driver) && !gone.contains(&l.driven));
    }

    pub fn duplicate(&mut self, ids: &[Id], offset: [f64; 3]) -> Vec<Id> {
        let mut out = Vec::new();
        for id in ids {
            if let Some(mut p) = self.part(*id).cloned() {
                p.id = self.fresh_id();
                p.name = format!("{} copy", p.name);
                for k in 0..3 {
                    p.transform.pos[k] += offset[k];
                }
                out.push(p.id);
                self.parts.push(p);
            }
        }
        out
    }

    /// Combine parts into one. The first id is the body for `Subtract`.
    pub fn combine(&mut self, ids: &[Id], op: BoolOp) -> Result<Id> {
        let members: Vec<Part> = ids.iter().filter_map(|i| self.part(*i).cloned()).collect();
        if members.len() < 2 {
            return Err(KernelError::InvalidDimension("select at least two parts to combine".into()));
        }
        // The group sits where its first member was, so it pivots sensibly.
        let anchor = Transform::at(members[0].transform.pos);
        let inv = anchor.matrix().inverse();
        let children = members
            .iter()
            .map(|p| Child {
                shape: p.shape.clone(),
                fill: p.fill,
                transform: to_transform(&(inv * p.transform.matrix())),
            })
            .collect();
        let (name, color) = (members[0].name.clone(), members[0].color);
        self.remove(ids);
        let id = self.add(Shape::Group { op, children }, Fill::Solid, anchor);
        if let Some(p) = self.part_mut(id) {
            p.name = name;
            p.color = color;
        }
        Ok(id)
    }

    /// Undo a combine: the members come back as separate parts.
    pub fn separate(&mut self, id: Id) -> Vec<Id> {
        let Some(part) = self.part(id).cloned() else { return Vec::new() };
        let Shape::Group { children, .. } = part.shape else { return Vec::new() };
        self.remove(&[id]);
        let base = part.transform.matrix();
        children
            .into_iter()
            .map(|c| self.add(c.shape, c.fill, to_transform(&(base * c.transform.matrix()))))
            .collect()
    }

    pub fn joint_of(&self, part: Id) -> Option<&Joint> {
        self.joints.iter().find(|j| j.part == part)
    }

    pub fn add_joint(&mut self, part: Id, kind: JointKind, origin: [f64; 3], axis: [f64; 3]) -> Id {
        self.joints.retain(|j| j.part != part);
        let id = self.fresh_id();
        let (min, max) = match kind {
            JointKind::Hinge => (-90.0, 90.0),
            JointKind::Slider => (0.0, 20.0),
        };
        let name = match kind {
            JointKind::Hinge => "hinge",
            JointKind::Slider => "slider",
        };
        self.joints.push(Joint {
            id,
            name: format!("{name} {id}"),
            part,
            kind,
            origin,
            axis,
            limited: false,
            min,
            max,
            value: 0.0,
        });
        id
    }

    /// Where a part is right now, with its joint's motion applied.
    pub fn pose(&self, part: &Part) -> DMat4 {
        let base = part.transform.matrix();
        match self.joint_of(part.id) {
            Some(j) => j.motion() * base,
            None => base,
        }
    }

    /// Set a joint and carry the motion through every link that depends on it.
    pub fn drive(&mut self, joint: Id, value: f64) {
        if let Some(j) = self.joints.iter_mut().find(|j| j.id == joint) {
            j.set(value);
        }
        // Chains are short; a bounded sweep also guards against link cycles.
        for _ in 0..self.links.len().min(64) {
            let mut changed = false;
            for l in self.links.clone() {
                let Some(src) = self.joints.iter().find(|j| j.id == l.driver).map(|j| j.value) else { continue };
                if let Some(dst) = self.joints.iter_mut().find(|j| j.id == l.driven) {
                    let v = l.offset + l.ratio * src;
                    if (dst.value - v).abs() > 1e-12 {
                        dst.value = v;
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
    }

    /// Place two gears already meshed, each on its own hinge, linked so that
    /// turning the first turns the second. Returns (driver joint, parts).
    pub fn add_gear_pair(&mut self, driver: GearSpec, driven: GearSpec, at: [f64; 3]) -> Result<(Id, [Id; 2])> {
        let m = gears::mesh_pair(&driver, &driven)?;
        let second = [at[0] + m.center_distance, at[1], at[2]];
        let a = self.add(Shape::Gear(driver), Fill::Solid, Transform::at(at));
        let b = self.add(
            Shape::Gear(driven),
            Fill::Solid,
            Transform { pos: second, rot_deg: [0.0, 0.0, m.phase.to_degrees()] },
        );
        let ja = self.add_joint(a, JointKind::Hinge, at, [0.0, 0.0, 1.0]);
        let jb = self.add_joint(b, JointKind::Hinge, second, [0.0, 0.0, 1.0]);
        self.links.push(Link { driver: ja, driven: jb, ratio: m.ratio, offset: 0.0 });
        Ok((ja, [a, b]))
    }

    pub fn to_json(&self) -> Result<String> {
        serde_json::to_string_pretty(self).map_err(|e| KernelError::Io(e.to_string()))
    }

    pub fn from_json(s: &str) -> Result<Document> {
        let doc: Document = serde_json::from_str(s).map_err(|e| KernelError::Io(e.to_string()))?;
        if doc.version > FILE_VERSION {
            return Err(KernelError::Io("this file was saved by a newer version".into()));
        }
        Ok(doc)
    }
}

/// Two parts occupying the same space.
#[derive(Clone, Debug, PartialEq)]
pub struct Clash {
    pub a: Id,
    pub b: Id,
    /// Overlapping volume in mm³.
    pub volume: f64,
    /// The overlapping region, for highlighting.
    pub region: crate::TriMesh,
}

/// Find every pair of solids (already in world position) that overlap by
/// more than `min_volume` mm³. Touching faces do not count.
pub fn find_clashes(solids: &[(Id, Solid)], min_volume: f64) -> Vec<Clash> {
    let mut out = Vec::new();
    for i in 0..solids.len() {
        let (alo, ahi) = solids[i].1.bounds();
        for j in i + 1..solids.len() {
            let (blo, bhi) = solids[j].1.bounds();
            if alo.cmpgt(bhi).any() || blo.cmpgt(ahi).any() {
                continue;
            }
            let hit = crate::guarded(|| Ok(solids[i].1.intersection_opt(&solids[j].1)));
            if let Ok(Some(common)) = hit {
                let volume = common.volume();
                if volume > min_volume {
                    out.push(Clash { a: solids[i].0, b: solids[j].0, volume, region: common.mesh() });
                }
            }
        }
    }
    out
}
