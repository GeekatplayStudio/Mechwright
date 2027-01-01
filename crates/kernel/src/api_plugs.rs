//! The part of the command API for the room that plugs need.

use serde_json::{Value, json};

use super::{Session, ToolSpec, arg, bad, need, round, schema};
use crate::devices::{self, Device};
use crate::mesh::Solid;
use crate::plugs::{self, Found, Need, Other, Trouble, Turn};
use crate::scene::Id;
use crate::shape::Shape;
use crate::{Result, drives};

const NAME: &str = "Room for plugs";
const TURNED: &str = "For right-angled plugs: where their cable goes, seen from outside with the top of the board up. straight, up, down, left or right. Default: as show_plug_room shows it, else straight.";

pub(super) fn tools() -> Vec<ToolSpec> {
    let t = |name, description, input_schema, read_only| ToolSpec { name, description, input_schema, read_only };
    vec![
        t("check_plug_room", "Find what keeps plugs, cards and jumper leads from going into a board: a wall without an opening, an opening that lets the metal tongue of a plug through but not its body (so the plug stays out by the thickness of the wall), something that stands where the cable goes, a lid too low above the pins, and metal beside an antenna. Needs a board placed with add_device, fit_device or an assembled add_enclosure. Changes nothing.", schema(&[
            ("board", "integer", "The board. Default: every visible board.", false),
            ("turned", "string", TURNED, false),
        ]), true),
        t("cut_plug_room", "Cut openings as large as the plugs into what keeps them out, as check_plug_room finds it. Parts that are locked or not printed stay as they are. Each cut part gets a new id (returned); the cut is a piece of it that can be changed or taken out again.", schema(&[
            ("board", "integer", "The board.", true),
            ("targets", "ids", "Parts to cut. Default: every printed part that is in the way.", false),
            ("margin", "number", "Room around each plug, mm. Default 0.5.", false),
            ("turned", "string", TURNED, false),
        ]), false),
        t("show_plug_room", "Show the room that the plugs, cards and leads of a board need as a see-through part that goes with the board and is never printed. What overlaps it in check_fit is in the way.", schema(&[
            ("board", "integer", "The board.", true),
            ("show", "boolean", "false: take it away again. Default true.", false),
            ("turned", "string", TURNED, false),
        ]), false),
    ]
}

fn said(found: &Found, room: &plugs::Room, part: &str) -> String {
    let c = &room.component;
    match (found.trouble, room.need) {
        (Trouble::Closed, Need::Card) => format!("{part} has no opening for the card of \"{c}\", or one that is too small."),
        (Trouble::Closed, _) => format!("{part} has no opening for \"{c}\", or one that is too small."),
        (Trouble::HeldOff { mm }, Need::Card) => format!("Fingers do not reach the card of \"{c}\": {part} keeps them {} mm away.", round(mm)),
        (Trouble::HeldOff { mm }, _) => format!("The body of a plug does not pass through {part}: in \"{c}\" it stays out by {} mm.", round(mm)),
        (Trouble::InTheWay { mm }, _) => format!("{part} stands {} mm in front of \"{c}\", where the plug and its cable go.", round(mm)),
        (Trouble::Low { mm }, _) => format!("{part} leaves {} mm above the pins of \"{c}\"; a jumper lead needs 15 mm.", round(mm)),
        (Trouble::Metal, _) => format!("{part} is metal and lies within 10 mm of \"{c}\": the radio gets weaker."),
    }
}

impl Session {
    pub(super) fn dispatch_plugs(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        Some(match tool {
            "check_plug_room" => self.check_plug_room(args),
            "cut_plug_room" => self.cut_plug_room(args),
            "show_plug_room" => self.show_plug_room(args),
            _ => return None,
        })
    }

    fn board(&self, id: Id) -> Result<&'static Device> {
        match &self.part(id)?.shape {
            Shape::Device(key) => devices::find(key),
            _ => None,
        }
        .ok_or_else(|| bad("`board` must be a board from the library: see list_devices and add_device"))
    }

    /// Which plugs are meant: those that were named, or those shown.
    fn turned(&self, args: &Value, board: Id) -> Result<Turn> {
        match arg::<String>(args, "turned")? {
            Some(id) => Turn::from_id(&id).ok_or_else(|| bad("`turned` is straight, up, down, left or right")),
            None => Ok(self.doc.plug_turn(board).unwrap_or_default()),
        }
    }

    /// What is in the way of this board.
    fn in_the_way(&self, board: Id, turn: Turn) -> Result<(&'static Device, Vec<Found>)> {
        let dev = self.board(board)?;
        let solids: Vec<(Id, Solid, bool)> = self
            .doc
            .parts
            .iter()
            .filter(|p| p.id != board && p.visible && plugs::shown(&p.shape).is_none())
            .filter(|p| !matches!(&p.shape, Shape::Device(k) if drives::Strand::from_id(k).is_some()) && crate::cables::Cable::of(&p.shape).is_none())
            .map(|p| Ok((p.id, self.placed(p.id)?, plugs::is_metal(&p.shape))))
            .collect::<Result<_>>()?;
        let others: Vec<Other> = solids.iter().map(|(id, solid, metal)| Other { id: *id, solid, metal: *metal }).collect();
        Ok((dev, plugs::look(dev, turn, &self.doc.pose(self.part(board)?), &others)?))
    }

    fn check_plug_room(&mut self, args: &Value) -> Result<Value> {
        let boards: Vec<Id> = match arg(args, "board")? {
            Some(id) => vec![id],
            None => self.doc.parts.iter().filter(|p| p.visible && matches!(&p.shape, Shape::Device(k) if devices::find(k).is_some_and(|d| !plugs::rooms(d, Turn::Straight).is_empty()))).map(|p| p.id).collect(),
        };
        if boards.is_empty() {
            return Err(bad("there is no board with connectors here: add one with add_device"));
        }
        let mut checked = Vec::new();
        let mut rows = Vec::new();
        for board in boards {
            let turn = self.turned(args, board)?;
            let (dev, found) = self.in_the_way(board, turn)?;
            let rooms = plugs::rooms(dev, turn);
            for f in &found {
                let room = &rooms[f.room];
                let name = &self.part(f.part)?.name;
                let mut row = json!({"board": board, "component": room.component, "need": room.need, "part": f.part, "part_name": name, "text": said(f, room, name)});
                if let (Value::Object(row), Ok(Value::Object(more))) = (&mut row, serde_json::to_value(f.trouble)) {
                    row.extend(more.into_iter().map(|(k, v)| (k, v.as_f64().map_or(v.clone(), |n| json!(round(n))))));
                }
                rows.push(row);
            }
            checked.push(json!({"board": board, "name": dev.name, "connectors": rooms.iter().filter(|r| r.need != Need::Antenna).count()}));
        }
        Ok(json!({"free": rows.is_empty(), "in_the_way": rows, "boards": checked}))
    }

    fn cut_plug_room(&mut self, args: &Value) -> Result<Value> {
        let board: Id = need(args, "board")?;
        let only: Option<Vec<Id>> = arg(args, "targets")?;
        let turn = self.turned(args, board)?;
        let (dev, found) = self.in_the_way(board, turn)?;
        let pose = self.doc.pose(self.part(board)?);
        let mut tools = plugs::cutters(dev, turn, &pose, &found, arg(args, "margin")?.unwrap_or(0.5))?;
        tools.retain(|(id, _)| only.as_ref().is_none_or(|o| o.contains(id)) && self.doc.part(*id).is_some_and(|p| !p.locked && !p.shape.is_bought()));
        if tools.is_empty() {
            return Err(bad("nothing to cut: no printed part that is not locked keeps a plug out"));
        }
        let cut = self.doc.cut_plug_room(tools, NAME)?;
        for (_, id) in &cut {
            self.solid(self.part(*id)?)?;
        }
        let left = self.in_the_way(board, turn)?.1;
        let rooms = plugs::rooms(dev, turn);
        let left: Vec<String> = left.iter().map(|f| Ok(said(f, &rooms[f.room], &self.part(f.part)?.name))).collect::<Result<_>>()?;
        Ok(json!({"cut": cut.iter().map(|(was, id)| json!({"was": was, "id": id})).collect::<Vec<_>>(), "ids": cut.iter().map(|c| c.1).collect::<Vec<_>>(), "still_in_the_way": left}))
    }

    fn show_plug_room(&mut self, args: &Value) -> Result<Value> {
        let board: Id = need(args, "board")?;
        self.board(board)?;
        if arg(args, "show")?.unwrap_or(true) {
            let turn = self.turned(args, board)?;
            return Ok(json!({"id": self.doc.show_plug_room(board, turn, NAME)?}));
        }
        let id = self.doc.plug_room(board);
        self.doc.remove(&id.into_iter().collect::<Vec<_>>());
        Ok(json!({"removed": id}))
    }
}
