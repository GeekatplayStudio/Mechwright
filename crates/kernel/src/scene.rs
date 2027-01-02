//! The document: parts, the joints that let them move, and the checks that
//! say whether they fit together.

use std::sync::Arc;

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
    /// Cannot be selected or moved by hand in the window.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    /// Drawn see-through, to look at what is inside or behind it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub see_through: bool,
    /// Id of the material the part is printed in (see `materials`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    /// Surfaces with a filament of their own (see `surfaces`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub surfaces: Vec<crate::surfaces::Surface>,
    /// The part this one is attached to. It follows every joint of that
    /// part and of the parts above it, the way a foot follows a thigh.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<Id>,
    /// The group it is listed under (see `PartGroup`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<Id>,
    /// What kind of fit its places have (see `fits`). Files from before
    /// fits have none: their gaps are only numbers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fits: Vec<crate::fits::FitNote>,
    /// How a plain solid was made, so that its gaps can be set again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made: Option<crate::fits::Made>,
    /// Scaled, tilted, twisted or bent after its shape is made.
    #[serde(default, skip_serializing_if = "crate::form::Form::is_plain")]
    pub form: crate::form::Form,
    /// Its other place: where it goes when the pieces are put together,
    /// or where it lies to be printed while they are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home: Option<Home>,
    /// What is bought and goes into it: magnets, screws, rods.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<crate::bought::Bought>,
    /// The wheels it runs on, when it is a belt or chain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub belt: Option<crate::follow::OnWheels>,
    /// Which of its numbers follow variables.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub formulas: Vec<crate::variables::Formula>,
    /// The number of its set of linked copies (see `linked`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alike: Option<Id>,
}

/// The other place of a piece that is laid out to print.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Home {
    pub place: Transform,
    /// The piece stands put together now, and `place` is where it prints.
    pub together: bool,
    /// Where it was put when it last went from one place to the other. What
    /// has moved it since moves the other place too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Transform>,
}

impl Part {
    /// Give it a second place.
    pub fn set_home(&mut self, place: Transform, together: bool) {
        self.home = Some(Home { place, together, from: Some(self.transform) });
    }

    /// Go to the other place, `moved` on from where that was.
    pub fn go_home(&mut self, moved: &DMat4) {
        if let Some(h) = &mut self.home {
            let to = if *moved == DMat4::IDENTITY { h.place } else { to_transform(&(*moved * h.place.matrix())) };
            h.place = std::mem::replace(&mut self.transform, to);
            h.from = Some(to);
            h.together = !h.together;
        }
    }

    /// How it has been moved over the plate since it was put here. Something
    /// that was tipped over has not only been moved.
    fn moved(&self) -> Option<DMat4> {
        let m = self.transform.matrix() * self.home?.from?.matrix().inverse();
        (m.z_axis.truncate().z > 1.0 - 1e-6).then_some(m)
    }
}

/// How pieces that belong together have been moved as one: as the piece that
/// has the same place in both, or as all of them if they went the same way.
/// Pieces that were laid out anew one by one still belong where they did.
pub fn moved_as_one(parts: &[&Part]) -> DMat4 {
    let near = |a: &DMat4, b: &DMat4| a.abs_diff_eq(*b, 1e-3);
    let stays = parts.iter().find(|p| p.home.is_some_and(|h| h.from.is_some_and(|f| near(&f.matrix(), &h.place.matrix()))));
    if let Some(stays) = stays {
        return stays.moved().unwrap_or(DMat4::IDENTITY);
    }
    let all: Option<Vec<DMat4>> = parts.iter().map(|p| p.moved()).collect();
    all.filter(|all| all.iter().all(|m| near(m, &all[0]))).and_then(|all| all.first().copied()).unwrap_or(DMat4::IDENTITY)
}

/// Parts that belong together in the parts list: a gear set, a case and
/// its board. It only names and gathers them; each part stays a part of
/// its own, with its own shape, place and joints.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PartGroup {
    pub id: Id,
    pub name: String,
}

impl Part {
    /// The part as it is built: its shape with everything done to it.
    pub fn solid(&self, fonts: &dyn crate::text::FontProvider) -> Result<Solid> {
        self.form.apply(&crate::shape::build(&self.shape, &self.fill, fonts)?)
    }

    /// What can be drawn of it without making its solid. Only belts and
    /// chains have that: they change in every frame while they run.
    pub fn looks(&self) -> Option<Result<crate::drives::Looks>> {
        let Shape::Device(id) = &self.shape else { return None };
        if self.fill != Fill::Solid || !self.form.is_plain() {
            return None;
        }
        crate::drives::Strand::from_id(id).map(|s| crate::guarded(|| s.looks()))
    }

    /// The part as it is printed: a spring that a joint bends is printed free.
    pub fn at_rest(&self) -> std::borrow::Cow<'_, Part> {
        let mut out = std::borrow::Cow::Borrowed(self);
        if matches!(&self.shape, Shape::Spring(s) if s.moved != 0.0) {
            if let Shape::Spring(s) = &mut out.to_mut().shape {
                s.moved = 0.0;
            }
        }
        // And a belt as it was laid.
        if let Shape::Device(id) = &self.shape {
            if let Some(s) = crate::drives::Strand::from_id(id).filter(|s| s.moved != 0.0) {
                out.to_mut().shape = Shape::Device(crate::drives::Strand { moved: 0.0, ..s }.id());
            }
        }
        out
    }

    /// Whether it is the same part, apart from how far a joint bends it now.
    pub fn same_made(&self, other: &Part) -> bool {
        let straight = |p: &Part| {
            let mut p = p.at_rest().into_owned();
            if let Shape::FlexCup(cup) = &mut p.shape {
                cup.wave_deg = 0.0;
            }
            p
        };
        self == other || matches!((&self.shape, &other.shape), (Shape::Spring(_), Shape::Spring(_)) | (Shape::FlexCup(_), Shape::FlexCup(_)) | (Shape::Device(_), Shape::Device(_))) && straight(self) == straight(other)
    }

    /// The same as one shape and its fill, to put into a group or a cut.
    pub fn body(&self) -> (Shape, Fill) {
        if self.form.is_plain() {
            return (self.shape.clone(), self.fill);
        }
        (Shape::Formed { base: Box::new(self.shape.clone()), fill: self.fill, form: self.form }, Fill::Solid)
    }

    /// Take a finished solid as the shape. What was done to the old one is
    /// in it already.
    pub fn become_solid(&mut self, solid: &Solid) {
        self.needs = self.bought();
        self.shape = Shape::from_solid(solid);
        self.fill = Fill::Solid;
        self.form = crate::form::Form::default();
    }

    /// All that is bought and goes into it: what was noted when it was made,
    /// and what its sizes say.
    pub fn bought(&self) -> Vec<crate::bought::Bought> {
        let mut all = self.needs.clone();
        crate::bought::add(&mut all, &crate::bought::inside(&self.shape));
        all
    }

    /// The part's colour and the name of its material, for export. What is
    /// painted on single surfaces is in `finish_on`.
    pub fn finish(&self) -> crate::export::Finish {
        crate::export::Finish::new(self.color, crate::materials::name_of(self.material.as_ref()).as_deref())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum JointKind {
    /// Turns about the axis; `value` is in degrees.
    Hinge,
    /// Slides along the axis; `value` is in millimetres.
    Slider,
}

/// The measurements of a printable ball joint.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BallJoint {
    /// Ball diameter, mm.
    pub diameter: f64,
    /// Gap between ball and socket all round, mm.
    pub clearance: f64,
    pub stem_diameter: f64,
    /// Stem length beyond the ball's surface, mm.
    pub stem_length: f64,
    /// Half-angle of the socket's opening, degrees from the stem. Smaller
    /// grips the ball harder and lets it tilt less.
    pub opening_deg: f64,
    /// Flex slots across the socket's rim (each one makes two cuts).
    pub slots: u32,
    pub slot_width: f64,
    pub segments: u32,
    /// The socket side is the one that moves.
    pub socket_moves: bool,
}

impl Default for BallJoint {
    fn default() -> Self {
        BallJoint { diameter: 8.0, clearance: 0.15, stem_diameter: 4.0, stem_length: 4.0, opening_deg: 55.0, slots: 2, slot_width: 0.8, segments: 32, socket_moves: false }
    }
}

impl BallJoint {
    /// How far the stem can lean from straight before it meets the rim.
    pub fn tilt_deg(&self) -> f64 {
        self.opening_deg - (self.stem_diameter / self.diameter).clamp(0.0, 1.0).asin().to_degrees()
    }

    /// How much wider the ball is than the mouth of the socket: what the
    /// rim has to spring open by when the ball is pushed in.
    pub fn snap_mm(&self) -> f64 {
        self.diameter - (self.diameter + 2.0 * self.clearance) * self.opening_deg.to_radians().sin()
    }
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
    /// A lid, a door or a latch: shut at zero, and it can be opened and
    /// shut with one command.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub opens: bool,
}

impl Joint {
    /// Where it stands when it is open; `None` for one that does not open.
    pub fn open_at(&self) -> Option<f64> {
        let far = if self.max.abs() >= self.min.abs() { self.max } else { self.min };
        (self.opens && self.limited && far != 0.0).then_some(far)
    }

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
    /// Rocking motion added on top, for cams, cranks and escapements:
    /// swing * sin(cycles * driver + phase), with the angle in degrees.
    #[serde(default)]
    pub swing: f64,
    #[serde(default)]
    pub cycles: f64,
    #[serde(default)]
    pub phase: f64,
    /// For linkages and cam followers, whose motion is no simple formula:
    /// what to add for each step of one full turn of the driver, evenly
    /// spaced from 0 degrees and repeating every turn.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub curve: Vec<f64>,
}

impl Link {
    /// Where the driven joint stands when the driver is at `driver`.
    pub fn at(&self, driver: f64) -> f64 {
        self.offset + self.ratio * driver + self.swing * (self.cycles * driver + self.phase).to_radians().sin() + self.table(driver)
    }

    /// A plain link: a ratio, with nothing added.
    pub fn plain(driver: Id, driven: Id, ratio: f64) -> Link {
        Link { driver, driven, ratio, offset: 0.0, swing: 0.0, cycles: 0.0, phase: 0.0, curve: Vec::new() }
    }

    fn table(&self, driver: f64) -> f64 {
        let n = self.curve.len();
        if n == 0 {
            return 0.0;
        }
        let x = driver.rem_euclid(360.0) / 360.0 * n as f64;
        let i = (x.floor() as usize).min(n - 1);
        let (a, b) = (self.curve[i], self.curve[(i + 1) % n]);
        a + (b - a) * (x - i as f64)
    }
}

/// The plates a design is laid out on when one is not enough: in a row to
/// the right of the first, which has the origin in its middle.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Plates {
    pub count: u32,
    /// From the middle of one plate to the middle of the next, mm.
    pub step: f64,
}

impl Plates {
    /// Plates of this width stand a fifth of it apart.
    pub fn of_width(width: f64) -> Self {
        Self { count: 1, step: (width * 1.2).max(1.0) }
    }

    /// Which plate something stands on whose middle is at `x`, from 0.
    pub fn at(&self, x: f64) -> usize {
        (x / self.step).round().clamp(0.0, f64::from(self.count.max(1) - 1)) as usize
    }

    /// Where the middle of a plate is.
    pub fn middle(&self, plate: usize) -> f64 {
        self.step * plate as f64
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub version: u32,
    pub parts: Vec<Part>,
    pub joints: Vec<Joint>,
    pub links: Vec<Link>,
    /// Springs that act on joints. Files from before that have none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub springs: Vec<crate::spring_work::SpringWork>,
    /// The groups parts are listed under. Files from before groups have none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<PartGroup>,
    /// Set when the parts are laid out on more than one plate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plates: Option<Plates>,
    /// The numbers of the commercial licences it was worked on under.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub made_under: Vec<String>,
    /// Named numbers that sizes and places can follow.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variables: Vec<crate::variables::Variable>,
    /// Sets of values for them: one design in several sizes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<crate::variants::Variant>,
    /// How sets of parts were made, to make them again with other numbers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recipes: Vec<crate::recipe::Recipe>,
    pub next_id: Id,
}

impl Default for Document {
    fn default() -> Self {
        Self { version: FILE_VERSION, parts: Vec::new(), joints: Vec::new(), links: Vec::new(), springs: Vec::new(), groups: Vec::new(), plates: None, made_under: Vec::new(), variables: Vec::new(), variants: Vec::new(), recipes: Vec::new(), next_id: 1 }
    }
}

/// Colours handed to new parts in turn; muted so the accent stays readable.
pub const PALETTE: [[u8; 3]; 8] = [
    [185, 190, 198],
    [217, 164, 65],
    [110, 168, 254],
    [76, 195, 138],
    [226, 125, 74],
    [178, 132, 222],
    [96, 196, 204],
    [222, 122, 142],
];

pub fn to_transform(m: &DMat4) -> Transform {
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
    /// The plates the parts stand on now, if there are several. Parts that
    /// are put together stand as they belong, and not on plates.
    pub fn laid_on(&self) -> Option<Plates> {
        self.plates.filter(|p| p.count > 1 && !self.parts.iter().any(|p| p.home.is_some_and(|h| h.together)))
    }

    pub(crate) fn fresh_id(&mut self) -> Id {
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
            locked: false,
            see_through: false,
            material: None,
            surfaces: Vec::new(),
            parent: None,
            group: None,
            fits: Vec::new(),
            made: None,
            form: crate::form::Form::default(),
            home: None,
            needs: Vec::new(),
            belt: None,
            formulas: Vec::new(),
            alike: None,
        });
        id
    }

    /// The parts listed under a group, in the order of the parts.
    pub fn members(&self, group: Id) -> Vec<Id> {
        self.parts.iter().filter(|p| p.group == Some(group)).map(|p| p.id).collect()
    }

    /// List the given parts under one new group. Parts that were in another
    /// group leave it. Returns the group, or `None` when no part exists.
    pub fn group_parts(&mut self, ids: &[Id], name: &str) -> Option<Id> {
        if !self.parts.iter().any(|p| ids.contains(&p.id)) {
            return None;
        }
        let group = self.fresh_id();
        for p in self.parts.iter_mut().filter(|p| ids.contains(&p.id)) {
            p.group = Some(group);
        }
        self.groups.push(PartGroup { id: group, name: name.to_owned() });
        self.tidy_groups();
        Some(group)
    }

    /// Take the given parts out of their groups. The parts stay.
    pub fn ungroup_parts(&mut self, ids: &[Id]) {
        for p in self.parts.iter_mut().filter(|p| ids.contains(&p.id)) {
            p.group = None;
        }
        self.tidy_groups();
    }

    /// Forget groups that no part is in, and memberships of groups that
    /// are gone.
    pub fn tidy_groups(&mut self) {
        let parts = &self.parts;
        self.groups.retain(|g| parts.iter().any(|p| p.group == Some(g.id)));
        let groups = &self.groups;
        for p in &mut self.parts {
            if p.group.is_some_and(|g| !groups.iter().any(|x| x.id == g)) {
                p.group = None;
            }
        }
    }

    pub fn remove(&mut self, ids: &[Id]) {
        self.parts.retain(|p| !ids.contains(&p.id));
        for p in &mut self.parts {
            if p.parent.is_some_and(|parent| ids.contains(&parent)) {
                p.parent = None;
            }
            // A belt that lost a wheel stays as it is.
            p.belt.take_if(|b| b.wheels.iter().any(|w| ids.contains(&w.part)));
        }
        let gone: Vec<Id> = self.joints.iter().filter(|j| ids.contains(&j.part)).map(|j| j.id).collect();
        self.joints.retain(|j| !gone.contains(&j.id));
        self.links.retain(|l| !gone.contains(&l.driver) && !gone.contains(&l.driven));
        self.tidy_springs();
        self.tidy_groups();
        self.tidy_recipes();
    }

    /// A copy made together with what it was attached to is attached to the
    /// copy of that, not to the original. `to` holds a copy for each of `from`.
    fn reattach_copies(&mut self, from: &[Id], to: &[Id]) {
        for part in self.parts.iter_mut().filter(|p| to.contains(&p.id)) {
            if let Some(i) = part.parent.and_then(|up| from.iter().position(|id| *id == up)) {
                part.parent = to.get(i).copied().or(part.parent);
            }
            crate::follow::copied(part, |id| from.iter().position(|f| *f == id).and_then(|i| to.get(i).copied()));
        }
        self.copy_recipes(from, to);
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
        self.reattach_copies(ids, &out);
        self.regroup_copies(ids, &out);
        out
    }

    /// A copy of one part of a group stays in that group. Copies of a whole
    /// group become a group of their own, named after it.
    fn regroup_copies(&mut self, from: &[Id], copies: &[Id]) {
        for group in self.groups.clone() {
            let members: Vec<Id> = self.parts.iter().filter(|p| p.group == Some(group.id) && !copies.contains(&p.id)).map(|p| p.id).collect();
            if members.len() < 2 || !members.iter().all(|m| from.contains(m)) {
                continue;
            }
            let twins: Vec<Id> = self.parts.iter().filter(|p| p.group == Some(group.id) && copies.contains(&p.id)).map(|p| p.id).collect();
            self.group_parts(&twins, &format!("{} copy", group.name));
        }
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
            .enumerate()
            .map(|(i, p)| {
                let (shape, fill) = p.body();
                // Fits are measured on the plain shape: one that was bent has none.
                let plain = p.form.is_plain();
                Child {
                    shape,
                    fill,
                    transform: to_transform(&(inv * p.transform.matrix())),
                    fits: if plain { p.fits.clone() } else { Vec::new() },
                    made: p.made.clone().filter(|_| plain),
                    name: p.name.clone(),
                    color: Some(p.color),
                    material: p.material.clone(),
                    surfaces: if i == 0 { Vec::new() } else { p.surfaces.clone() },
                    off: false,
                    formulas: if plain { crate::variables::without_places(&p.formulas) } else { Vec::new() },
                }
            })
            .collect();
        let (name, color, material) = (members[0].name.clone(), members[0].color, members[0].material.clone());
        // What is painted on the first stays where it is; like its colour,
        // that of the others comes back when they are parts again.
        let map = inv * members[0].transform.matrix();
        let surfaces = members[0].surfaces.iter().map(|s| s.mapped(&map)).collect();
        // What was attached to a member stays attached to the result, and
        // the result stays attached to what the body was attached to.
        // Not to what hangs under a member either: that will hang under the
        // result, and the two would hold each other.
        let below: Vec<Id> = ids.iter().flat_map(|i| self.descendants(*i)).collect();
        let parent = members[0].parent.filter(|p| !ids.contains(p) && !below.contains(p));
        let group = members[0].group;
        // A linked body takes its copies along, unless one of them is in it.
        let alike = members[0].alike.filter(|a| members[1..].iter().all(|m| m.alike != Some(*a)));
        // It stands where its first member stood, for the same reason.
        let formulas = crate::variables::only_places(&members[0].formulas);
        // What is only cut away brings nothing along.
        let mut needs = members[0].needs.clone();
        if op != BoolOp::Subtract {
            members[1..].iter().for_each(|m| crate::bought::add(&mut needs, &m.needs));
        }
        let attached: Vec<Id> = self.parts.iter().filter(|p| !ids.contains(&p.id) && p.parent.is_some_and(|x| ids.contains(&x))).map(|p| p.id).collect();
        let joints: Vec<Joint> = self.joints_of(members[0].id).cloned().collect();
        let links = self.links.clone();
        let springs = self.springs.clone();
        let groups = self.groups.clone();
        let recipes = self.recipes.clone();
        let used: Vec<Id> = members.iter().map(|m| m.id).collect();
        self.remove(ids);
        let id = self.add(Shape::Group { op, children }, Fill::Solid, anchor);
        if let Some(p) = self.part_mut(id) {
            p.name = name;
            p.color = color;
            p.material = material;
            p.surfaces = surfaces;
            p.parent = parent;
            p.group = group;
            p.needs = needs;
            p.formulas = formulas;
            p.alike = alike;
        }
        // The result is listed where its body was, even when that group
        // had no other part left.
        if let Some(g) = groups.into_iter().find(|g| Some(g.id) == group && !self.groups.iter().any(|x| x.id == g.id)) {
            self.groups.push(g);
        }
        for p in &mut self.parts {
            if attached.contains(&p.id) {
                p.parent = Some(id);
            }
        }
        // The body keeps its joints, so a limb can be reshaped without
        // losing how it moves.
        let kept: Vec<Id> = joints.iter().map(|j| j.id).collect();
        self.joints.extend(joints.into_iter().map(|j| Joint { part: id, ..j }));
        for l in links {
            let alive = |x: Id| self.joints.iter().any(|j| j.id == x);
            if (kept.contains(&l.driver) || kept.contains(&l.driven)) && alive(l.driver) && alive(l.driven) {
                self.links.push(l);
            }
        }
        // And the springs that push it, if they are still there.
        self.springs = springs;
        self.tidy_springs();
        self.recipes = recipes;
        self.recipes_into(&used, id);
        self.tidy_recipes();
        Ok(id)
    }

    /// Every part attached to `id`, directly or through other parts.
    pub fn descendants(&self, id: Id) -> Vec<Id> {
        let mut out: Vec<Id> = Vec::new();
        let mut frontier = vec![id];
        while let Some(at) = frontier.pop() {
            for p in &self.parts {
                if p.parent == Some(at) && p.id != id && !out.contains(&p.id) {
                    out.push(p.id);
                    frontier.push(p.id);
                }
            }
        }
        out
    }

    /// Attach a part to another, or detach it with `None`. Refused when it
    /// would make a part its own ancestor.
    pub fn set_parent(&mut self, id: Id, parent: Option<Id>) -> Result<()> {
        let bad = |s: &str| KernelError::InvalidDimension(s.into());
        if self.part(id).is_none() {
            return Err(bad("there is no such part"));
        }
        if let Some(parent) = parent {
            if self.part(parent).is_none() {
                return Err(bad("the parent part does not exist"));
            }
            if parent == id || self.descendants(id).contains(&parent) {
                return Err(bad("a part cannot be attached to itself or to something attached to it"));
            }
        }
        if let Some(p) = self.part_mut(id) {
            p.parent = parent;
        }
        Ok(())
    }

    /// Copies of parts turned about an axis: `count` copies spread over
    /// `total_deg` (360 spaces them evenly around a full circle, the
    /// originals being the first position). Returns the new ids.
    pub fn circular_copy(&mut self, ids: &[Id], origin: [f64; 3], axis: [f64; 3], count: u32, total_deg: f64) -> Result<Vec<Id>> {
        let axis = DVec3::from_array(axis).try_normalize().ok_or_else(|| KernelError::InvalidDimension("the axis has no direction".into()))?;
        let o = DVec3::from_array(origin);
        let full = (total_deg.abs() - 360.0).abs() < 1e-9;
        let step = if full { total_deg / f64::from(count + 1) } else { total_deg / f64::from(count.max(1)) };
        if !(1..=1000).contains(&count) {
            return Err(KernelError::InvalidDimension("`count` is 1 to 1000".into()));
        }
        let mut out = Vec::new();
        for k in 1..=count {
            let made_before = out.len();
            let from: Vec<Id> = ids.iter().copied().filter(|id| self.part(*id).is_some()).collect();
            let turn = DMat4::from_translation(o) * DMat4::from_quat(DQuat::from_axis_angle(axis, (step * f64::from(k)).to_radians())) * DMat4::from_translation(-o);
            for id in ids {
                let Some(mut p) = self.part(*id).cloned() else { continue };
                p.id = self.fresh_id();
                p.name = format!("{} {}", p.name, k + 1);
                p.transform = to_transform(&(turn * p.transform.matrix()));
                out.push(p.id);
                self.parts.push(p);
            }
            let made = out[made_before..].to_vec();
            self.reattach_copies(&from, &made);
        }
        if out.is_empty() {
            return Err(KernelError::InvalidDimension("nothing to copy: give part ids and a count of at least 1".into()));
        }
        Ok(out)
    }

    /// Join two parts with a printable ball joint. A ball on a stem is
    /// added to `ball_part`; a matching socket, with an opening for the
    /// stem and slots that let it flex, is cut into `socket_part`. `center`
    /// is the middle of the ball and `direction` points from the socket
    /// out along the stem. The moving side gets a joint at the ball's
    /// centre and is attached to the other side. Returns the new ids of
    /// the ball part and the socket part, and the joint.
    pub fn add_ball_joint(&mut self, ball_part: Id, socket_part: Id, center: [f64; 3], direction: [f64; 3], spec: &BallJoint) -> Result<(Id, Id, Id)> {
        let bad = |s: String| KernelError::InvalidDimension(s);
        if ball_part == socket_part || self.part(ball_part).is_none() || self.part(socket_part).is_none() {
            return Err(bad("a ball joint needs two different parts that exist".into()));
        }
        let r = spec.diameter / 2.0;
        let stem_r = spec.stem_diameter / 2.0;
        if !(r > 0.5) || !(spec.clearance >= 0.0) || !(stem_r > 0.0) || !(spec.stem_length >= 0.0) {
            return Err(bad("the ball must be more than 1 mm across, and the stem and clearance must not be negative".into()));
        }
        if stem_r >= r * 0.9 {
            return Err(bad(format!("the stem ({} mm) must be clearly thinner than the ball ({} mm)", spec.stem_diameter, spec.diameter)));
        }
        let stem_half_angle = (stem_r / r).asin().to_degrees();
        if !(spec.opening_deg > stem_half_angle + 1.0 && spec.opening_deg < 85.0) {
            return Err(bad(format!("the opening half-angle must be between {:.0} and 85 degrees: wider than the stem, narrower than the ball", stem_half_angle + 1.0)));
        }
        let dir = DVec3::from_array(direction).try_normalize().ok_or_else(|| bad("the direction has no length".into()))?;
        let c = DVec3::from_array(center);
        let q = DQuat::from_rotation_arc(DVec3::Z, dir);
        // A child shape whose own Z runs along the stem, with its base at `p`.
        let at = |p: DVec3| to_transform(&DMat4::from_rotation_translation(q, p));
        let seg = spec.segments.clamp(8, 96);

        // The ball and its stem. Spheres rest on their lowest point.
        let ball = self.add(Shape::Sphere { radius: r, segments: seg }, Fill::Solid, at(c - dir * r));
        let mut add = vec![ball_part, ball];
        if spec.stem_length > 0.0 {
            add.push(self.add(Shape::Cylinder { radius: stem_r, top_radius: stem_r, height: r * 0.5 + spec.stem_length, segments: seg }, Fill::Solid, at(c + dir * (r * 0.5))));
        }
        let ball_id = self.combine(&add, BoolOp::Add)?;

        // The socket: room for the ball, a cone for the stem to swing in,
        // and slots so the rim can spring open when the ball is pushed in.
        let room = r + spec.clearance;
        let reach = 2.0 * room + spec.stem_length;
        let mut cut = vec![socket_part];
        cut.push(self.add(Shape::Sphere { radius: room, segments: seg }, Fill::Solid, at(c - dir * room)));
        cut.push(self.add(Shape::Cylinder { radius: 0.05, top_radius: 0.05 + reach * spec.opening_deg.to_radians().tan(), height: reach, segments: seg }, Fill::Solid, at(c)));
        for k in 0..spec.slots.min(6) {
            let turn = DQuat::from_axis_angle(DVec3::Z, std::f64::consts::PI * f64::from(k) / f64::from(spec.slots.max(1)));
            let m = DMat4::from_rotation_translation(q * turn, c - dir * (room * 0.35));
            cut.push(self.add(Shape::Box { size: [spec.slot_width.max(0.2), room * 3.2, room * 0.35 + reach] }, Fill::Solid, to_transform(&m)));
        }
        let socket_id = self.combine(&cut, BoolOp::Subtract)?;

        let (moving, fixed) = if spec.socket_moves { (socket_id, ball_id) } else { (ball_id, socket_id) };
        let joint = self.add_joint(moving, JointKind::Hinge, center, dir.to_array());
        if let Some(j) = self.joints.iter_mut().find(|j| j.id == joint) {
            j.name = "ball".into();
            j.limited = true;
            j.min = -180.0;
            j.max = 180.0;
        }
        // A joint already on the fixed side would now be on a part that is
        // attached to the moving one; attaching checks for that loop.
        self.set_parent(moving, Some(fixed))?;
        Ok((ball_id, socket_id, joint))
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
        // The base and its lid side by side, what is loose in rows before them.
        let small = case.parts.iter().skip(2).map(|p| p.solid.bounds()).map(|(lo, hi)| (hi.x - lo.x).max(hi.y - lo.y)).fold(0.0, f64::max) + 4.0;
        let row = ((2.0 * case.outer[0] + 10.0) / small).floor().max(1.0) as usize;
        let place = |i: usize, closed: bool| {
            let mut t = match i {
                _ if closed => case.parts[i].position_hint,
                0 | 1 => Transform::at([i as f64 * (case.outer[0] + 10.0), 0.0, 0.0]),
                _ => Transform::at([small / 2.0 - case.outer[0] / 2.0 + ((i - 2) % row) as f64 * small, -case.outer[1] / 2.0 - 10.0 - small * ((i - 2) / row) as f64, 0.0]),
            };
            for k in 0..3 {
                t.pos[k] += at[k];
            }
            t
        };
        // Build every mesh before touching the document.
        for (i, part) in case.parts.iter().enumerate() {
            let t = place(i, assembled);
            let id = self.add(Shape::from_solid(&part.solid), Fill::Solid, t);
            if let Some(p) = self.part_mut(id) {
                p.name = format!("{} {}", device.name, part.name);
                if part.name.starts_with("light pipe") {
                    p.color = [214, 234, 248];
                }
                // Only noted: a case is one solid and is made again as a whole.
                if ids.is_empty() {
                    let by = if options.clearance == crate::devices::EnclosureOptions::default().clearance { crate::fits::By::Usual } else { crate::fits::By::Typed };
                    p.fits.push(crate::fits::FitNote { place: "case".into(), fit: crate::fits::Fit::Loose, gap: options.clearance, by, inside: None });
                }
            }
            ids.push(id);
        }
        // The board is screwed to the base, the lid is screwed down.
        for (id, buy) in ids.iter().zip([&case.layout.buy, &case.lid_screws]) {
            if let Some(p) = self.part_mut(*id) {
                crate::bought::add(&mut p.needs, buy);
            }
        }
        let board = with_board.then(|| {
            let mut t = case.board;
            for i in 0..3 {
                t.pos[i] += at[i];
            }
            self.add_device(device, t)
        });
        // Without a board in it, it can be closed and laid out again.
        if board.is_none() && ids.len() > 1 {
            for (i, id) in ids.iter().enumerate() {
                let other = place(i, !assembled);
                if let Some(p) = self.part_mut(*id) {
                    p.set_home(other, assembled);
                }
            }
            self.group_parts(&ids, &device.name);
        }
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
        if !part.form.is_plain() {
            return Err(bad("the part is scaled or bent: set that back first, so that the board fits inside"));
        }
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
            crate::bought::add(&mut p.needs, &features.report.buy);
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
        part.needs = part.bought();
        part.shape = Shape::Mesh(mesh.into());
        part.fill = Fill::Solid;
        part.form = crate::form::Form::default();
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
        let group = self.groups.iter().find(|g| Some(g.id) == part.group).cloned();
        self.remove(&[id]);
        let base = part.transform.matrix();
        let (mut painted, rest) = crate::surfaces::taken_apart(&part.surfaces, &children);
        // What is on none of them stays with the first, where it is missed.
        if let (Some(first), Some(c)) = (painted.first_mut(), children.first()) {
            let back = c.transform.matrix().inverse();
            first.extend(rest.iter().map(|s| s.mapped(&back)));
        }
        let out: Vec<Id> = children
            .into_iter()
            .zip(painted)
            .map(|(mut c, painted)| {
                let at = base * c.transform.matrix();
                c.surfaces.extend(painted);
                self.add_piece(c, at)
            })
            .collect();
        // What was listed under a group stays there when taken apart.
        if let Some(g) = group {
            if !self.groups.iter().any(|x| x.id == g.id) {
                self.groups.push(g.clone());
            }
            for p in self.parts.iter_mut().filter(|p| out.contains(&p.id)) {
                p.group = Some(g.id);
            }
        }
        out
    }

    /// The first joint of a part: for most parts the only one.
    pub fn joint_of(&self, part: Id) -> Option<&Joint> {
        self.joints_of(part).next()
    }

    /// The joints of a part in the order they act: each carries the ones
    /// before it along.
    pub fn joints_of(&self, part: Id) -> impl Iterator<Item = &Joint> {
        self.joints.iter().filter(move |j| j.part == part)
    }

    /// The part whose joint moves this one, or the topmost it is fixed to,
    /// and whether it moves at all. Parts of one body stay together.
    pub fn body_of(&self, id: Id) -> (Id, bool) {
        let mut at = id;
        // No more steps than there are parts: a file may hold a circle.
        for _ in 0..=self.parts.len() {
            if self.joint_of(at).is_some() {
                return (at, true);
            }
            match self.part(at).and_then(|p| p.parent) {
                Some(parent) => at = parent,
                None => break,
            }
        }
        (at, false)
    }

    /// What all joints of a part together do to it.
    pub fn motion_of(&self, part: Id) -> DMat4 {
        self.joints_of(part).fold(DMat4::IDENTITY, |m, j| j.motion() * m)
    }

    pub fn add_joint(&mut self, part: Id, kind: JointKind, origin: [f64; 3], axis: [f64; 3]) -> Id {
        // Links to the joint that goes would name a joint that is not there.
        let gone: Vec<Id> = self.joints.iter().filter(|j| j.part == part).map(|j| j.id).collect();
        self.joints.retain(|j| j.part != part);
        self.links.retain(|l| !gone.contains(&l.driver) && !gone.contains(&l.driven));
        self.tidy_springs();
        self.add_another_joint(part, kind, origin, axis)
    }

    /// Give a part one more joint, after those it has: a key that turns and
    /// also slides. The axis is described with all joints at zero.
    pub fn add_another_joint(&mut self, part: Id, kind: JointKind, origin: [f64; 3], axis: [f64; 3]) -> Id {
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
            opens: false,
        });
        id
    }

    /// Where a part is right now, with its joint's motion applied.
    pub fn pose(&self, part: &Part) -> DMat4 {
        let mut m = part.transform.matrix();
        // The part's own joint acts first, then those of the parts it is
        // attached to, outward. Joints are described in the rest position,
        // so a hip carries the knee's axis along with the leg.
        let mut at = Some(part);
        for _ in 0..64 {
            let Some(p) = at else { break };
            m = self.motion_of(p.id) * m;
            at = p.parent.and_then(|id| self.part(id));
        }
        m
    }

    /// Set a joint and carry the motion through every link that depends on it.
    pub fn drive(&mut self, joint: Id, value: f64) {
        if let Some(j) = self.joints.iter_mut().find(|j| j.id == joint) {
            j.set(value);
        }
        self.carry();
    }

    /// The same without stopping at the limits: to show a mechanism that is
    /// wound for several turns.
    pub fn drive_past(&mut self, joint: Id, value: f64) {
        if let Some(j) = self.joints.iter_mut().find(|j| j.id == joint) {
            j.value = value;
        }
        self.carry();
    }

    pub(crate) fn carry(&mut self) {
        // Chains are short; a bounded sweep also guards against link cycles.
        for _ in 0..self.links.len().min(64) {
            let mut changed = false;
            for l in self.links.clone() {
                let Some(src) = self.joints.iter().find(|j| j.id == l.driver).map(|j| j.value) else { continue };
                if let Some(dst) = self.joints.iter_mut().find(|j| j.id == l.driven) {
                    let v = l.at(src);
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
        self.bend_cups();
        self.bend_springs();
        self.run_belts();
    }

    /// The cup of a strain-wave drive is bent where its plug points: as far
    /// as the plug has turned past the cup itself.
    fn bend_cups(&mut self) {
        for part in &mut self.parts {
            let Shape::FlexCup(cup) = &mut part.shape else { continue };
            let Some(own) = self.joints.iter().find(|j| j.part == part.id) else { continue };
            let Some(plug) = self.links.iter().find(|l| l.driven == own.id).and_then(|l| self.joints.iter().find(|j| j.id == l.driver)) else { continue };
            cup.wave_deg = (plug.value - own.value).rem_euclid(360.0);
        }
    }

    /// Place two gears already meshed, each on its own hinge, linked so that
    /// turning the first turns the second. Returns (driver joint, parts).
    pub fn add_gear_pair(&mut self, driver: GearSpec, driven: GearSpec, at: [f64; 3]) -> Result<(Id, [Id; 2])> {
        if !driver.is_cylindrical() {
            return self.add_gears_across(driver, driven, at);
        }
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
        self.links.push(Link::plain(ja, jb, m.ratio));
        Ok((ja, [a, b]))
    }

    /// A bevel or crown gear with the gear that stands across it. The second
    /// is put roughly where it belongs and then matched like any other.
    fn add_gears_across(&mut self, driver: GearSpec, driven: GearSpec, at: [f64; 3]) -> Result<(Id, [Id; 2])> {
        let bad = |text: String| KernelError::InvalidDimension(text);
        let (away, high, tilt) = match (driver.kind, driver.crown_place()) {
            (_, Some((height, middle))) => (middle, height, 90.0),
            (gears::GearKind::Bevel { .. }, _) => (driver.pitch_radius(), driver.cone_tip(), -driver.axes_deg),
            _ => return Err(bad("automatic meshing needs a spur, helical, herringbone, bevel or crown gear".into())),
        };
        let mut doc = self.clone();
        let a = doc.add(Shape::Gear(driver), Fill::Solid, Transform::at(at));
        let place = Transform { pos: [at[0] + away, at[1], at[2] + high], rot_deg: [0.0, tilt, 0.0] };
        let b = doc.add(Shape::Gear(driven), Fill::Solid, place);
        let report = doc.match_gears(&[a, b], &crate::gear_train::MatchOptions::default())?;
        let joint = report.gears[0].joint.filter(|_| report.matched() == 1);
        let Some(joint) = joint else {
            return Err(bad(report.gears[1].notes.first().map_or_else(|| "these two gears do not fit each other".into(), |n| n.text.clone())));
        };
        *self = doc;
        Ok((joint, [a, b]))
    }

    pub fn to_json(&self) -> Result<String> {
        serde_json::to_string_pretty(self).map_err(|e| KernelError::Io(e.to_string()))
    }

    pub fn from_json(s: &str) -> Result<Document> {
        let mut doc: Document = serde_json::from_str(s).map_err(|e| KernelError::Io(e.to_string()))?;
        if doc.version > FILE_VERSION {
            return Err(KernelError::Io("this file was saved by a newer version".into()));
        }
        // A file that was edited by hand or damaged: two things with one
        // number would be changed and deleted together.
        let mut ids: Vec<Id> = doc.parts.iter().map(|p| p.id).chain(doc.joints.iter().map(|j| j.id)).chain(doc.groups.iter().map(|g| g.id)).chain(doc.springs.iter().map(|s| s.id)).chain(doc.variables.iter().map(|v| v.id)).chain(doc.variants.iter().map(|v| v.id)).collect();
        let most = ids.iter().copied().max().unwrap_or(0);
        ids.sort_unstable();
        if ids.first() == Some(&0) || ids.windows(2).any(|w| w[0] == w[1]) {
            return Err(KernelError::Io("this file is damaged: two of its parts, joints or groups have the same number".into()));
        }
        doc.next_id = doc.next_id.max(most.saturating_add(1));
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
/// more than `min_volume` mm³. Touching faces do not count. To look at the
/// same parts again and again, keep a [`crate::clash::Finder`].
pub fn find_clashes(solids: &[(Id, Solid)], min_volume: f64) -> Vec<Clash> {
    use crate::clash::{Body, Finder, Skin, in_parallel};
    let boxes: Vec<_> = solids.iter().map(|s| s.1.bounds()).collect();
    // Only parts with something near them are worth preparing.
    let near = |i: usize| (0..solids.len()).any(|j| i != j && !(boxes[i].0.cmpgt(boxes[j].1).any() || boxes[j].0.cmpgt(boxes[i].1).any()));
    let bodies: Vec<Body> = in_parallel(solids.len(), |i| near(i).then(|| Body { id: solids[i].0, solid: Arc::new(solids[i].1.clone()), skin: Arc::new(Skin::new(&solids[i].1.mesh())), pose: DMat4::IDENTITY }))
        .into_iter()
        .flatten()
        .collect();
    Finder::default().find(&bodies, min_volume, &|_, _| false)
}
