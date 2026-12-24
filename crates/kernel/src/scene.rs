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
    /// Id of the material the part is printed in (see `materials`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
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
            material: None,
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
        let (name, color, material) = (members[0].name.clone(), members[0].color, members[0].material.clone());
        self.remove(ids);
        let id = self.add(Shape::Group { op, children }, Fill::Solid, anchor);
        if let Some(p) = self.part_mut(id) {
            p.name = name;
            p.color = color;
            p.material = material;
        }
        Ok(id)
    }

    /// Add a board from the device library as a stand-in part.
    pub fn add_device(&mut self, device: &crate::devices::Device, transform: Transform) -> Id {
        let id = self.add(Shape::Device(device.id.clone()), Fill::Solid, transform);
        if let Some(p) = self.part_mut(id) {
            p.name = device.name.clone();
            p.color = [46, 125, 80];
        }
        id
    }

    /// Add a printable case for a device: a base with mounting posts and
    /// openings, and a lid if asked for. The parts lie side by side in
    /// print orientation, or sit assembled with the board inside.
    pub fn add_enclosure(&mut self, device: &crate::devices::Device, options: &crate::devices::EnclosureOptions, at: [f64; 3], assembled: bool, with_board: bool) -> Result<(Vec<Id>, Option<Id>, crate::devices::FitReport)> {
        let case = crate::devices::enclosure(device, options)?;
        let mut ids = Vec::new();
        let mut shift = 0.0;
        // Build every mesh before touching the document.
        for part in &case.parts {
            let mut t = if assembled { part.position_hint } else { Transform::at([shift, 0.0, 0.0]) };
            for i in 0..3 {
                t.pos[i] += at[i];
            }
            shift += case.outer[0] + 10.0;
            let id = self.add(Shape::from_solid(&part.solid), Fill::Solid, t);
            if let Some(p) = self.part_mut(id) {
                p.name = format!("{} {}", device.name, part.name);
            }
            ids.push(id);
        }
        let board = with_board.then(|| {
            let mut t = case.board;
            for i in 0..3 {
                t.pos[i] += at[i];
            }
            self.add_device(device, t)
        });
        Ok((ids, board, case.layout))
    }

    /// Fit a device into a hollow part the user made: add mounting posts
    /// under the board's holes and cut openings for its connectors, buttons,
    /// lights and screens. With `resize`, a plain box is first given the
    /// size the board needs. The board sits centred, long side along X.
    pub fn fit_device(&mut self, target: Id, device: &crate::devices::Device, options: &crate::devices::EnclosureOptions, resize: bool, with_board: bool, fonts: &dyn crate::text::FontProvider) -> Result<(Id, Option<Id>, crate::devices::FitReport)> {
        use crate::devices::{LidStyle, fit_into, posts_and_cutouts};
        let bad = |s: &str| KernelError::InvalidDimension(s.into());
        let mut part = self.part(target).cloned().ok_or_else(|| bad("there is no such part"))?;
        if matches!(part.fill, Fill::Solid) {
            if resize && matches!(part.shape, Shape::Box { .. }) {
                part.fill = Fill::Shell { wall: options.wall, open_top: true, infill: 0.0 };
            } else {
                return Err(bad("the part is solid: give it a wall thickness first, so there is room inside for the board"));
            }
        }
        let Fill::Shell { wall, open_top, .. } = part.fill else { unreachable!() };
        let mut opts = options.clone();
        opts.wall = wall;
        opts.floor = wall;
        opts.lid = if open_top { LidStyle::None } else { LidStyle::Flat };
        let roof = if open_top { 0.0 } else { wall };
        if resize {
            if let Shape::Box { size } = &mut part.shape {
                let need = fit_into(1000.0, 1000.0, 1000.0, device, &opts)?.required_inner;
                *size = [need[0] + 2.0 * wall, need[1] + 2.0 * wall, need[2] + wall + roof];
            }
        }
        let (lo, hi) = crate::shape::build(&part.shape, &Fill::Solid, fonts)?.bounds();
        let inner = [hi.x - lo.x - 2.0 * wall, hi.y - lo.y - 2.0 * wall, hi.z - lo.z - wall - roof];
        let features = posts_and_cutouts(inner[0], inner[1], inner[2], device, &opts)?;
        // The features are measured from the middle of the inner floor.
        let floor = DVec3::new((lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0, lo.z + wall);
        let place = DMat4::from_translation(floor);
        let mesh = |s: &Solid| Shape::from_solid(&s.transformed(&place));
        let add = features.add.as_ref().map(mesh);
        let cut = features.subtract.as_ref().map(mesh);

        let (name, at) = (part.name.clone(), part.transform);
        if let Some(p) = self.part_mut(target) {
            p.shape = part.shape.clone();
            p.fill = part.fill;
        }
        let mut id = target;
        for (mesh, op) in [(add, BoolOp::Add), (cut, BoolOp::Subtract)] {
            if let Some(mesh) = mesh {
                let extra = self.add(mesh, Fill::Solid, at);
                id = self.combine(&[id, extra], op)?;
            }
        }
        if let Some(p) = self.part_mut(id) {
            p.name = name;
        }
        let board = with_board.then(|| {
            let local = floor + DVec3::from_array(features.report.board.pos);
            let world = at.matrix().transform_point3(local);
            self.add_device(device, Transform { pos: world.to_array(), rot_deg: at.rot_deg })
        });
        Ok((id, board, features.report))
    }

    /// Replace a part's shape with an editable mesh. Its sizes can no longer
    /// be typed; its points, edges and faces can be moved instead.
    pub fn set_mesh(&mut self, id: Id, mesh: crate::edit::EditMesh) -> Result<()> {
        let part = self.part_mut(id).ok_or_else(|| KernelError::InvalidDimension("there is no such part".into()))?;
        part.shape = Shape::Mesh(mesh);
        part.fill = Fill::Solid;
        Ok(())
    }

    /// Cut the hole a bolt needs into each of `targets`: a thread the bolt
    /// screws into, or a hole it passes through. The bolt stays where it is.
    /// Each target becomes a group that subtracts the hole, so it can be
    /// separated again. Returns the new ids of the targets.
    pub fn cut_for_fastener(&mut self, bolt: Id, targets: &[Id], thread: bool) -> Result<Vec<Id>> {
        use crate::fasteners::{FastenerKind, Fit, Head, HoleKind, HoleSpec, Recess};
        let part = self.part(bolt).ok_or_else(|| KernelError::InvalidDimension("there is no such part".into()))?;
        let Shape::Fastener(spec) = &part.shape else {
            return Err(KernelError::InvalidDimension("select a bolt first: holes are cut where a bolt sits".into()));
        };
        let FastenerKind::Bolt { head, length } = spec.kind else {
            return Err(KernelError::InvalidDimension("only bolts cut holes; this is a nut, washer or standoff".into()));
        };
        let hole = HoleSpec {
            size: spec.size,
            kind: if thread { HoleKind::Threaded } else { HoleKind::Clearance(Fit::Normal) },
            depth: None,
            recess: if head == Head::Countersunk { Recess::Countersink } else { Recess::None },
            simplified: spec.simplified,
            segments: spec.segments,
            ..HoleSpec::default()
        };
        // One pitch deeper than the bolt, so it never bottoms out.
        let shape = Shape::Hole { spec: hole, length: length + spec.size.pitch() };
        let at = part.transform;
        let mut out = Vec::new();
        for target in targets.iter().filter(|t| **t != bolt) {
            if self.part(*target).is_none() {
                continue;
            }
            let cutter = self.add(shape.clone(), Fill::Solid, at);
            out.push(self.combine(&[*target, cutter], BoolOp::Subtract)?);
        }
        if out.is_empty() {
            return Err(KernelError::InvalidDimension("no part to cut: the bolt has to pass through another part".into()));
        }
        Ok(out)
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
