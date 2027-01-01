//! Room for plugs: how much space the plug, the card or the leads of each
//! connector of a board need, and what stands in it.
//!
//! A connector that looks free may still be useless. The metal tongue of a
//! plug passes through a small opening, but the body behind it does not, so
//! a wall holds the plug off by its thickness. Everything here is measured
//! from the mouth of the connector, along the way the plug comes in.

use glam::{DMat4, DVec3};
use manifold_rust::linalg::Vec3;
use manifold_rust::manifold::Manifold;
use manifold_rust::types::OpType;
use serde::Serialize;

use crate::devices::{Component, ComponentKind, Device, Exit, Side};
use crate::mesh::{BoolOp, Solid};
use crate::scene::{Document, Id};
use crate::shape::{Fill, Shape};
use crate::{KernelError, Result, guarded};

/// A plug held off no further than this still makes contact.
pub const SLACK: f64 = 1.0;
/// A wall holds a plug off; what reaches further out than this is in its way.
const WALL: f64 = 8.0;
/// The plastic end of a jumper lead on a pin, with a little of its bend.
const LEAD: f64 = 15.0;
/// Metal nearer than this weakens an antenna on a board.
const AERIAL: f64 = 10.0;
/// The tongue of a plug is this much smaller than the mouth, each side.
const TONGUE: f64 = 0.5;
/// Less shared material than this is a touch, mm³.
const TOUCH: f64 = 0.05;

/// The body of a plug, or the fingers that pull a card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plug {
    pub wide: f64,
    pub high: f64,
    pub long: f64,
}

/// What is put into a connector from outside. USB-C is from the standard of
/// the connector (release 2.0, figures 3-3 and 3-79): bodies up to 35 long
/// that stand 12.85 x 7 apart with half a millimetre between them. The
/// others are usual sizes, rounded up: makers of cables differ.
pub fn plug(kind: ComponentKind) -> Option<Plug> {
    use ComponentKind as K;
    let p = |wide, high, long| Some(Plug { wide, high, long });
    match kind {
        K::UsbC => p(12.35, 6.5, 35.0),
        K::UsbMicro => p(11.0, 8.5, 30.0),
        K::UsbMini => p(11.0, 9.0, 30.0),
        K::UsbA => p(16.0, 8.0, 35.0),
        K::UsbB => p(13.0, 12.0, 35.0),
        K::Hdmi => p(21.0, 12.0, 40.0),
        K::MiniHdmi => p(15.0, 9.0, 35.0),
        K::MicroHdmi => p(12.5, 9.0, 35.0),
        K::Ethernet => p(14.0, 12.0, 35.0),
        K::AudioJack => p(10.0, 10.0, 30.0),
        K::BarrelJack => p(11.0, 11.0, 35.0),
        // Two fingertips.
        K::SdCard => p(16.0, 8.0, 12.0),
        _ => None,
    }
}

/// Where the cable of a plug leaves it: straight back, or to a side as on a
/// right-angled plug. Left and right are as seen from outside, looking at
/// the connector with the top of the board up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Turn {
    #[default]
    Straight,
    Up,
    Down,
    Left,
    Right,
}

impl Turn {
    pub const ALL: [Turn; 5] = [Turn::Straight, Turn::Up, Turn::Down, Turn::Left, Turn::Right];

    pub fn id(self) -> &'static str {
        match self {
            Turn::Straight => "straight",
            Turn::Up => "up",
            Turn::Down => "down",
            Turn::Left => "left",
            Turn::Right => "right",
        }
    }

    pub fn from_id(id: &str) -> Option<Turn> {
        Turn::ALL.into_iter().find(|t| t.id() == id)
    }
}

/// How far a right-angled plug comes out of its connector: as thick as its
/// body and a little for the bend.
fn elbow(p: &Plug) -> f64 {
    p.high + 8.0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Need {
    Plug,
    Card,
    Leads,
    Antenna,
}

/// The space one connector needs, in the axes of the board.
#[derive(Clone, Debug, PartialEq)]
pub struct Room {
    pub component: String,
    pub kind: ComponentKind,
    pub need: Need,
    /// The body of the plug, from the mouth outward.
    pub body: [[f64; 3]; 2],
    /// Its tongue: the same way, as thin as the mouth.
    pub tongue: [[f64; 3]; 2],
    /// The axis it comes along, and whether outward is up it.
    way: (usize, bool),
}

impl Room {
    /// Where the cable leaves the plug, which way, and how far that is from
    /// the connector along the plug.
    pub(crate) fn leaves(&self, turn: Turn) -> (DVec3, DVec3, f64) {
        let (lo, hi) = (DVec3::from_array(self.body[0]), DVec3::from_array(self.body[1]));
        let (axis, up) = self.way;
        let outward = DVec3::AXES[axis] * if up { 1.0 } else { -1.0 };
        // In line with the connector: the tongue knows its middle.
        let mut at = (DVec3::from_array(self.tongue[0]) + DVec3::from_array(self.tongue[1])) / 2.0;
        let end = |way: DVec3| {
            let i = way.abs().max_position();
            if way[i] > 0.0 { hi[i] } else { lo[i] }
        };
        let side = match turn {
            _ if self.need != Need::Plug => None,
            Turn::Straight => None,
            Turn::Up => Some(DVec3::Z),
            Turn::Down => Some(DVec3::NEG_Z),
            Turn::Right => Some(DVec3::Z.cross(outward)),
            Turn::Left => Some(outward.cross(DVec3::Z)),
        };
        let Some(side) = side else {
            at[axis] = end(outward);
            return (at, outward, hi[axis] - lo[axis]);
        };
        at[axis] = (lo[axis] + hi[axis]) / 2.0;
        let i = side.abs().max_position();
        let before = at[i];
        at[i] = end(side);
        (at, side, (hi[axis] - lo[axis]) / 2.0 + (at[i] - before).abs())
    }

    /// How far from the mouth a stretch of space begins and ends.
    fn from_mouth(&self, lo: DVec3, hi: DVec3) -> (f64, f64) {
        let (axis, up) = self.way;
        let mouth = self.body[usize::from(!up)][axis];
        if up { (lo[axis] - mouth, hi[axis] - mouth) } else { (mouth - hi[axis], mouth - lo[axis]) }
    }

    /// The body without the stretch a wall may take, grown by `margin`.
    fn cut(&self, from: f64, margin: f64) -> [[f64; 3]; 2] {
        let (axis, up) = self.way;
        let [mut lo, mut hi] = self.body;
        for i in (0..3).filter(|i| *i != axis) {
            lo[i] -= margin;
            hi[i] += margin;
        }
        if up { lo[axis] += from } else { hi[axis] -= from }
        [lo, hi]
    }
}

/// Lower and upper end of a component in height, the board's underside at 0.
fn heights(dev: &Device, c: &Component) -> (f64, f64) {
    match c.side {
        Side::Top => (dev.board.thickness + c.z, dev.board.thickness + c.z + c.h),
        Side::Bottom => (-c.z - c.h, -c.z),
    }
}

/// The face a plug covers at the side of a board: lower and upper corner,
/// across and up. At least as large as the connector, which may be a stack.
pub(crate) fn face(dev: &Device, c: &Component) -> Option<[[f64; 2]; 2]> {
    let p = plug(c.kind)?;
    let (from, to) = match c.exits {
        Exit::PlusX | Exit::MinusX => (c.y, c.y + c.d),
        Exit::PlusY | Exit::MinusY => (c.x, c.x + c.w),
        Exit::Up | Exit::None => return None,
    };
    let (z0, z1) = heights(dev, c);
    let around = |a: f64, b: f64, size: f64| {
        let (middle, half) = ((a + b) / 2.0, (b - a).max(size) / 2.0);
        (middle - half, middle + half)
    };
    let (a, b) = (around(from, to, p.wide), around(z0, z1, p.high));
    Some([[a.0, b.0], [a.1, b.1]])
}

/// The space that the connectors of a board need.
pub fn rooms(dev: &Device, turn: Turn) -> Vec<Room> {
    let mut out = Vec::new();
    for c in &dev.components {
        let (z0, z1) = heights(dev, c);
        let room = |need, way, body, tongue| Room { component: c.name.clone(), kind: c.kind, need, body, tongue, way };
        if c.kind == ComponentKind::Antenna && c.exits == Exit::None {
            let body = [[c.x - AERIAL, c.y - AERIAL, z0 - AERIAL], [c.x + c.w + AERIAL, c.y + c.d + AERIAL, z1 + AERIAL]];
            out.push(room(Need::Antenna, (2, true), body, body));
            continue;
        }
        if c.exits == Exit::Up {
            if matches!(c.kind, ComponentKind::GpioHeader | ComponentKind::PinHeader) {
                let body = [[c.x, c.y, z1], [c.x + c.w, c.y + c.d, z1 + LEAD]];
                out.push(room(Need::Leads, (2, true), body, body));
            }
            continue;
        }
        let (Some(mut p), Some([mut lo, mut hi])) = (plug(c.kind), face(dev, c)) else { continue };
        let (axis, up) = match c.exits {
            Exit::PlusX => (0, true),
            Exit::MinusX => (0, false),
            Exit::PlusY => (1, true),
            _ => (1, false),
        };
        if turn != Turn::Straight && c.kind != ComponentKind::SdCard {
            let middle = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
            // To the right is up the Y axis at +X, and down the X axis at +Y.
            let (way, more) = match turn {
                Turn::Up => (1, true),
                Turn::Down => (1, false),
                Turn::Right => (0, (axis == 0) == up),
                _ => (0, (axis == 0) != up),
            };
            if more { hi[way] = hi[way].max(middle[way] + p.long) } else { lo[way] = lo[way].min(middle[way] - p.long) }
            p.long = elbow(&p);
        }
        let (near, size) = if axis == 0 { (c.x, c.w) } else { (c.y, c.d) };
        let along = if up { (near + size, near + size + p.long) } else { (near - p.long, near) };
        let solid = |lo: [f64; 2], hi: [f64; 2]| match axis {
            0 => [[along.0, lo[0], lo[1]], [along.1, hi[0], hi[1]]],
            _ => [[lo[0], along.0, lo[1]], [hi[0], along.1, hi[1]]],
        };
        let (from, to) = if axis == 0 { (c.y, c.y + c.d) } else { (c.x, c.x + c.w) };
        let thin = |a: f64, b: f64| (a + TONGUE.min((b - a) / 4.0), b - TONGUE.min((b - a) / 4.0));
        let (a, b) = (thin(from, to), thin(z0, z1));
        let need = if c.kind == ComponentKind::SdCard { Need::Card } else { Need::Plug };
        out.push(room(need, (axis, up), solid(lo, hi), solid([a.0, b.0], [a.1, b.1])));
    }
    out
}

fn block([lo, hi]: [[f64; 3]; 2]) -> Manifold {
    let size = Vec3::new(hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]);
    Manifold::cube(size, false).translate(Vec3::new(lo[0], lo[1], lo[2]))
}

/// A speck at a place, to measure from.
pub(crate) fn spot(at: [f64; 3], half: f64) -> Result<Solid> {
    Solid::checked(block([at.map(|v| v - half), at.map(|v| v + half)]))
}

/// The room a component itself takes on its board.
pub(crate) fn body(dev: &Device, c: &Component) -> Result<Solid> {
    let (z0, z1) = heights(dev, c);
    Solid::checked(block([[c.x, c.y, z0], [c.x + c.w, c.y + c.d, z1]]))
}

// ---------------------------------------------------------------------------
// The stand-in that shows the room
// ---------------------------------------------------------------------------

/// What the name of a stand-in for the room of a board begins with.
const MARK: &str = "plugs@";

/// The name under which a part shows the room of this board.
pub fn key(dev: &Device, turn: Turn) -> String {
    match turn {
        Turn::Straight => format!("{MARK}{}", dev.id),
        _ => format!("{MARK}{}#{}", dev.id, turn.id()),
    }
}

/// The board whose room a part shows, and for which plugs.
pub fn shown(shape: &Shape) -> Option<(&'static Device, Turn)> {
    let Shape::Device(key) = shape else { return None };
    of_key(key)
}

pub fn of_key(key: &str) -> Option<(&'static Device, Turn)> {
    let key = key.strip_prefix(MARK)?;
    let (id, turn) = key.split_once('#').unwrap_or((key, Turn::Straight.id()));
    Some((crate::devices::find(id)?, Turn::from_id(turn)?))
}

/// The room for plugs, cards and leads as one body in the axes of the board.
/// It begins where a wall may still stand, so what touches it is in the way.
pub fn solid(dev: &Device, turn: Turn) -> Result<Solid> {
    guarded(|| {
        let all: Vec<Manifold> = rooms(dev, turn).iter().filter(|r| r.need != Need::Antenna).map(|r| block(r.cut(SLACK, 0.0))).collect();
        if all.is_empty() {
            return Err(KernelError::InvalidDimension(format!("{} has no connector that a plug goes into", dev.name)));
        }
        Solid::checked(Manifold::batch_boolean(&all, OpType::Add))
    })
}

// ---------------------------------------------------------------------------
// What is in the way
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum Trouble {
    /// There is no opening for it, or one that is too small.
    Closed,
    /// The plug stays out by this much.
    HeldOff { mm: f64 },
    /// Something begins this far from the mouth.
    InTheWay { mm: f64 },
    /// This much is free above the pins.
    Low { mm: f64 },
    /// Metal beside an antenna.
    Metal,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// Which of the rooms.
    pub room: usize,
    /// The part that is in the way.
    pub part: Id,
    pub trouble: Trouble,
}

/// Something that may be in the way, in world axes.
pub struct Other<'a> {
    pub id: Id,
    pub solid: &'a Solid,
    pub metal: bool,
}

/// What stands in the room of a board that lies at `pose`.
pub fn look(dev: &Device, turn: Turn, pose: &DMat4, others: &[Other]) -> Result<Vec<Found>> {
    guarded(|| {
        let mut out = Vec::new();
        let back = pose.inverse();
        for (i, room) in rooms(dev, turn).iter().enumerate() {
            let body = Solid::checked(block(room.body))?.transformed(pose);
            let (lo, hi) = body.bounds();
            let mut tongue = None;
            for other in others.iter().filter(|o| room.need != Need::Antenna || o.metal) {
                let (a, b) = other.solid.bounds();
                if a.cmpgt(hi).any() || b.cmplt(lo).any() {
                    continue;
                }
                let Some(shared) = body.intersection_opt(other.solid).filter(|s| s.volume() > TOUCH) else { continue };
                let (lo, hi) = shared.transformed(&back).bounds();
                let (near, far) = room.from_mouth(lo, hi);
                let trouble = match room.need {
                    Need::Antenna => Trouble::Metal,
                    Need::Leads => Trouble::Low { mm: near.max(0.0) },
                    Need::Plug | Need::Card => {
                        let tongue = match &tongue {
                            Some(t) => t,
                            None => tongue.insert(Solid::checked(block(room.tongue))?.transformed(pose)),
                        };
                        if far <= SLACK + 0.01 {
                            continue;
                        } else if far > WALL {
                            Trouble::InTheWay { mm: near.max(0.0) }
                        } else if tongue.intersection_opt(other.solid).is_some_and(|s| s.volume() > TOUCH) {
                            Trouble::Closed
                        } else {
                            Trouble::HeldOff { mm: far }
                        }
                    }
                };
                out.push(Found { room: i, part: other.id, trouble });
            }
        }
        Ok(out)
    })
}

/// What to take out of each part so that the plugs go in, in world axes.
/// Leads and antennas cut nothing: there is no one right opening for them.
pub fn cutters(dev: &Device, turn: Turn, pose: &DMat4, found: &[Found], margin: f64) -> Result<Vec<(Id, Solid)>> {
    if !(margin.is_finite() && (0.0..=10.0).contains(&margin)) {
        return Err(KernelError::InvalidDimension("the room around a plug is 0 to 10 mm".into()));
    }
    guarded(|| {
        let rooms = rooms(dev, turn);
        let mut out: Vec<(Id, Vec<Manifold>)> = Vec::new();
        for f in found {
            let room = &rooms[f.room];
            if !matches!(room.need, Need::Plug | Need::Card) {
                continue;
            }
            // From the mouth on: the board comes no further.
            let tool = block(room.cut(0.0, margin));
            match out.iter_mut().find(|o| o.0 == f.part) {
                Some(o) => o.1.push(tool),
                None => out.push((f.part, vec![tool])),
            }
        }
        out.into_iter().map(|(id, tools)| Ok((id, Solid::checked(Manifold::batch_boolean(&tools, OpType::Add))?.transformed(pose)))).collect()
    })
}

/// Whether this part is metal as far as an antenna is concerned: bought
/// parts other than boards, belts and the room itself.
pub fn is_metal(shape: &Shape) -> bool {
    match shape {
        Shape::Device(key) => crate::components::resolve(key).is_some(),
        Shape::Spring(spec) => spec.bought(),
        _ => false,
    }
}

impl Document {
    /// The part that shows the room of a board, if there is one.
    pub fn plug_room(&self, board: Id) -> Option<Id> {
        self.parts.iter().find(|p| p.parent == Some(board) && shown(&p.shape).is_some()).map(|p| p.id)
    }

    /// The plugs for which the room of a board is shown.
    pub fn plug_turn(&self, board: Id) -> Option<Turn> {
        Some(shown(&self.part(self.plug_room(board)?)?.shape)?.1)
    }

    /// Show the room of a board as a see-through part that goes with it.
    pub fn show_plug_room(&mut self, board: Id, turn: Turn, name: &str) -> Result<Id> {
        let none = || KernelError::InvalidDimension("choose a board from the library: only those have plugs".into());
        let part = self.part(board).ok_or_else(none)?;
        let Shape::Device(key_of) = &part.shape else { return Err(none()) };
        let dev = crate::devices::find(key_of).ok_or_else(none)?;
        // Fail before anything changes.
        solid(dev, turn)?;
        let shape = Shape::Device(key(dev, turn));
        if let Some(id) = self.plug_room(board) {
            let changed = self.part(id).is_some_and(|p| p.shape != shape);
            if let Some(p) = self.part_mut(id).filter(|_| changed) {
                p.shape = shape;
            }
            return Ok(id);
        }
        let (at, visible) = (part.transform, part.visible);
        let id = self.add(shape, Fill::Solid, at);
        if let Some(p) = self.part_mut(id) {
            p.name = name.to_string();
            p.color = [240, 170, 60];
            p.see_through = true;
            p.visible = visible;
        }
        self.set_parent(id, Some(board))?;
        Ok(id)
    }

    /// Cut openings for the plugs. Gives back the parts that were cut: each
    /// has a new number.
    pub fn cut_plug_room(&mut self, tools: Vec<(Id, Solid)>, name: &str) -> Result<Vec<(Id, Id)>> {
        let mut out = Vec::new();
        for (id, tool) in tools {
            let at = self.part(id).map(|p| self.pose(p) * p.transform.matrix().inverse());
            let Some(carried) = at else { continue };
            // A joint may have moved the part: the piece goes where the part
            // stands at rest.
            let extra = self.add(Shape::from_solid(&tool.transformed(&carried.inverse())), Fill::Solid, Default::default());
            if let Some(p) = self.part_mut(extra) {
                p.name = name.to_string();
            }
            out.push((id, self.combine(&[id, extra], BoolOp::Subtract)?));
        }
        Ok(out)
    }
}
