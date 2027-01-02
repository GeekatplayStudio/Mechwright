//! The part of the command API that splits big models into pieces, lays
//! them out and puts them together again, and writes the assembly sheet.

use std::fmt::Write as _;
use std::path::PathBuf;

use glam::{DMat4, DVec3};
use serde_json::{Value, json};

use super::{Field, Id, Session, ToolSpec, arg, bad, need, round, schema};
use crate::bought::{self, Bought, Kind};
use crate::mechanisms::Piece;
use crate::mesh::Solid;
use crate::scene::to_transform;
use crate::shape::{Fill, Shape};
use crate::snapshot::{View, base64, png, render_marked};
use crate::splitting::{Join, LEAST_ROOM, Made, Split};
use crate::{Result, export};

/// Kept free around a piece on the plate, mm.
const EDGE: f64 = 3.0;

const JOIN: &str = "What goes across the cuts: pins (default; loose, printed, in holes on both sides), pegs (stand on the lower piece of level cuts; pins in the others), clips (loose, they snap into both sides), dovetail (tongues that slide in from above; pins in level cuts), magnets (bought discs) or none. Where a wall is too thin for it, small pins are used.";
const SIZE: Field = ("size", "number", "Diameter of a pin, peg or magnet, width of a clip or tongue, mm. 0 (default) takes the largest that suits; 6 for magnets.", false);
const MAGNET: Field = ("magnet_height", "number", "Thickness of the disc magnets, mm. Default 3.", false);
const GAP: Field = ("clearance", "number", "Space around what goes into the other piece, mm per side. Default 0.1.", false);

pub(super) fn choices(tool: &str, field: &str) -> &'static str {
    match (tool, field) {
        ("add_join_test", "join") => "pins pegs clips dovetail magnets",
        ("split_model", "join") => "none pins pegs clips dovetail magnets",
        ("assembly_sheet" | "drawing_sheet", "language") => "en ru",
        _ => "",
    }
}

pub(super) fn tools() -> Vec<ToolSpec> {
    let t = |name, description, input_schema, read_only| ToolSpec { name, description, input_schema, read_only };
    vec![
        t("split_model", "Split a part that is too large for the printer into pieces that fit, with something across every cut that brings them together. The cuts are flat, and each is moved to where there is material for the joints. Every piece gets a number on a face that is hidden later. The part becomes piece 1; pieces and loose pins are new parts in one group. They are laid out to print, or stay in place with `assembled`; put_together changes between the two. Returns the pieces, what joins them, what to buy, and `bare`: pairs that nothing joins.", schema(&[
            ("part", "id", "The part to split.", true),
            ("printer", "vec3", "Room of the printer, [x, y, z] in mm. 3 mm at the edges are kept free. Default [220, 220, 220].", false),
            ("pieces_x", "integer", "How many pieces along x; 0 (default) for as many as the printer needs.", false),
            ("pieces_y", "integer", "The same along y.", false),
            ("pieces_z", "integer", "The same along z.", false),
            ("join", "string", JOIN, false),
            SIZE, MAGNET, GAP,
            ("count", "integer", "Joints on each face; 0 chooses by its size. Default 0.", false),
            ("numbers", "boolean", "Number the pieces. Default true.", false),
            ("assembled", "boolean", "true: the pieces stay where they are. false (default): laid out as they print.", false),
        ]), false),
        t("add_join_test", "Two small blocks with one joint between them, the same as split_model makes, to try its fit before a big print.", schema(&[
            ("join", "string", JOIN, false),
            SIZE, MAGNET, GAP,
            ("position", "vec3", "Where the middle of its underside goes, [x, y, z] in mm. Default [0, 0, 0].", false),
            ("name", "string", "Name shown in the parts list.", false),
            ("color", "string", "Display colour as #rrggbb.", false),
        ]), false),
        t("put_together", "Move pieces that know both places between the two: put together, or laid out to print. Pieces of split_model know them.", schema(&[
            ("ids", "ids", "The pieces. Default: every part that knows both places.", false),
            ("together", "boolean", "true: together. false: laid out. Default: the other of what most of them are now.", false),
        ]), false),
        t("assembly_sheet", "Write a page that shows how the parts go together: a picture with the parts pulled apart and numbered, and a list with how many of each, their sizes and what to buy. Pieces that are laid out to print are shown where they belong. Opens in any browser, and prints on paper.", schema(&[
            ("path", "string", "Absolute path to write, ending in .html.", true),
            ("ids", "ids", "Parts to show. Default: every visible part.", false),
            ("title", "string", "Heading. Default: the name of the group or first part.", false),
            ("explode", "number", "How far the parts are pulled apart: 0.5 moves each half its distance further out. Default 0.5.", false),
            ("language", "string", "Language of the page: en (default) or ru.", false),
        ]), true),
    ]
}

/// The split that these inputs ask for.
pub fn split(args: &Value) -> Result<Split> {
    let printer = arg::<[f64; 3]>(args, "printer")?.unwrap_or([220.0; 3]);
    if printer.iter().any(|v| !v.is_finite() || *v < LEAST_ROOM) {
        return Err(bad(format!("`printer` is at least {LEAST_ROOM} mm each way")));
    }
    let mut pieces = [0; 3];
    for (n, name) in pieces.iter_mut().zip(["pieces_x", "pieces_y", "pieces_z"]) {
        *n = arg::<u32>(args, name)?.unwrap_or(0);
        if *n > 100 {
            return Err(bad(format!("`{name}` is at most 100")));
        }
    }
    Ok(Split {
        room: [printer[0] - 2.0 * EDGE, printer[1] - 2.0 * EDGE, printer[2] - EDGE],
        pieces,
        join: Join::parse(&arg::<String>(args, "join")?.unwrap_or_else(|| "pins".into()))?,
        size: arg(args, "size")?.unwrap_or(0.0),
        magnet: arg(args, "magnet_height")?.unwrap_or(3.0),
        gap: arg(args, "clearance")?.unwrap_or(0.1),
        count: arg(args, "count")?.unwrap_or(0),
        numbers: arg(args, "numbers")?.unwrap_or(true),
    })
}

/// The magnets that are glued into each piece.
fn magnets(made: &Made, s: &Split, ids: &[Id]) -> Vec<(Id, Bought)> {
    let size = made.used.iter().find(|u| u.0 == Join::Magnets).map_or(0.0, |u| u.1);
    made.bits.iter().zip(ids).filter(|(b, _)| b.magnets > 0).map(|(b, id)| (*id, Bought::new(Kind::Magnet, size, s.magnet, b.magnets))).collect()
}

impl Session {
    pub(super) fn dispatch_splitting(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        Some(match tool {
            "split_model" => self.split_model(args),
            "add_join_test" => self.add_join_test(args),
            "put_together" => self.put_together(args),
            "assembly_sheet" => self.assembly_sheet(args),
            _ => return None,
        })
    }

    fn split_model(&mut self, args: &Value) -> Result<Value> {
        let id: Id = need(args, "part")?;
        let how = split(args)?;
        let source = self.part(id)?.clone();
        if source.shape.is_line() {
            return Err(bad("this path is only a line: give it a shape first"));
        }
        if source.shape.is_bought() {
            return Err(bad("this is a bought part: it cannot be split"));
        }
        let whole = self.solid(&source)?.mesh();
        let made = how.build(&self.placed(id)?)?;
        let back = self.doc.pose(&source).inverse();
        let jointed = self.doc.joints.iter().any(|j| j.part == id);
        let mut ids = Vec::new();
        for (i, bit) in made.bits.iter().enumerate() {
            let own = bit.solid.transformed(&back);
            let surfaces = crate::surfaces::carry_over(&source.surfaces, &whole, &own.mesh(), &DMat4::IDENTITY);
            let new = if i == 0 {
                if let Some(part) = self.doc.part_mut(id) {
                    part.become_solid(&own);
                }
                self.doc.let_go(&[id]);
                id
            } else {
                self.doc.add(Shape::from_solid(&own), Fill::Solid, source.transform)
            };
            if let Some(part) = self.doc.part_mut(new) {
                part.name = format!("{} {}", source.name, bit.number);
                part.color = source.color;
                part.material = source.material.clone();
                part.surfaces = surfaces;
                // A part on a joint takes its pieces along.
                part.parent = if jointed && new != id { Some(id) } else { source.parent };
            }
            ids.push(new);
        }
        let mut turns: Vec<Option<DMat4>> = vec![None; ids.len()];
        for l in &made.loose {
            let new = self.doc.add(Shape::Fixed(l.solid.transformed(&back).mesh().into()), Fill::Solid, source.transform);
            if let Some(part) = self.doc.part_mut(new) {
                part.name = l.name.to_owned();
                part.color = source.color;
                part.material = source.material.clone();
                part.parent = if jointed { Some(id) } else { source.parent };
            }
            ids.push(new);
            turns.push(Some(l.lay));
        }
        self.doc.group_parts(&ids, &source.name);
        let assembled = arg::<bool>(args, "assembled")?.unwrap_or(false);
        // Parts on joints are carried about, so they keep the one place.
        if !jointed && source.parent.is_none() {
            self.lay_to_print(&ids, &turns, [how.room[0] + 2.0 * EDGE, how.room[1] + 2.0 * EDGE], assembled)?;
        }
        let rows: Vec<Value> = made
            .bits
            .iter()
            .zip(&ids)
            .map(|(b, id)| {
                let (lo, hi) = b.solid.bounds();
                json!({"id": id, "number": b.number, "size_mm": super::r3((hi - lo).to_array()), "numbered": b.marked})
            })
            .collect();
        let bare: Vec<_> = made.seams.iter().filter(|s| s.joints == 0 && how.join != Join::None).map(|s| s.between).collect();
        let buy = self.put_in(&magnets(&made, &how, &ids));
        let mut out = json!({
            "pieces": rows,
            "loose": ids[made.bits.len()..].to_vec(),
            "cuts_mm": made.cuts.iter().map(|c| c.iter().map(|v| round(*v)).collect()).collect::<Vec<Vec<f64>>>(),
            "joints": made.used.iter().map(|(join, size, count)| json!({"kind": join.id(), "size_mm": round(*size), "count": count})).collect::<Vec<_>>(),
            "meet": made.seams.iter().map(|s| json!({"pieces": s.between, "area_mm2": round(s.area), "joints": s.joints})).collect::<Vec<_>>(),
            "bare": bare,
            "small_pins_instead": made.instead,
            "buy": buy,
        });
        if let Some(bend) = made.strain {
            out["clip_stretch_percent"] = json!(round(bend));
        }
        Ok(out)
    }

    /// Lay parts out as they print, in the middle of the plate, and keep
    /// where they were. With `assembled` they are back there afterwards.
    pub(super) fn lay_to_print(&mut self, ids: &[Id], turns: &[Option<DMat4>], plate: [f64; 2], assembled: bool) -> Result<()> {
        let together: Vec<_> = ids.iter().filter_map(|i| self.doc.part(*i)).map(|p| p.transform).collect();
        for (i, turn) in ids.iter().zip(turns) {
            if let (Some(part), Some(turn)) = (self.doc.part_mut(*i), turn) {
                part.transform = to_transform(&(*turn * part.transform.matrix()));
            }
        }
        // Pieces of one model in one colour: no tower. They may lie either way.
        let bed = crate::layout::Bed { wide: plate[0] - 2.0 * EDGE, deep: Some(plate[1] - 2.0 * EDGE), gap: 5.0, turn: true, tower: 0.0 };
        self.arrange(ids, plate[0], &bed)?;
        for (i, place) in ids.iter().zip(together) {
            if let Some(part) = self.doc.part_mut(*i) {
                part.set_home(place, false);
                if assembled {
                    part.go_home(&DMat4::IDENTITY);
                }
            }
        }
        Ok(())
    }

    fn add_join_test(&mut self, args: &Value) -> Result<Value> {
        let (block, how) = crate::splitting::test_block(&split(args)?)?;
        let made = how.build(&block)?;
        let mut pieces: Vec<Piece> = Vec::new();
        let mut x = 0.0;
        let name = arg::<String>(args, "name")?.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "Joint test".into());
        for (what, solid) in made.bits.iter().map(|b| (format!("{name} {}", b.number), b.solid.clone())).chain(made.loose.iter().map(|l| (l.name.to_owned(), l.solid.transformed(&l.lay)))) {
            let (lo, hi) = solid.bounds();
            let solid: Solid = solid.translated(DVec3::new(x - lo.x, -(lo.y + hi.y) / 2.0, -lo.z));
            x += hi.x - lo.x + 5.0;
            pieces.push(Piece::still(&what, solid));
        }
        for p in &mut pieces {
            p.pos[0] -= (x - 5.0) / 2.0;
        }
        let mut out = self.add_pieces(pieces, args)?;
        let ids: Vec<Id> = out["parts"].as_array().into_iter().flatten().filter_map(|p| p["id"].as_u64()).collect();
        self.doc.group_parts(&ids, &name);
        out["id"] = out["parts"][0]["id"].clone();
        out["joints_made"] = made.used.iter().map(|(join, size, count)| json!({"kind": join.id(), "size_mm": round(*size), "count": count})).collect();
        out["buy"] = self.put_in(&magnets(&made, &how, &ids));
        Ok(out)
    }

    fn put_together(&mut self, args: &Value) -> Result<Value> {
        let ids = arg::<Vec<Id>>(args, "ids")?;
        if let Some(ids) = &ids {
            for id in ids {
                self.part(*id)?;
            }
        }
        let all: Vec<_> = self.doc.parts.iter().filter(|p| p.home.is_some() && ids.as_ref().is_none_or(|ids| ids.contains(&p.id))).collect();
        if all.is_empty() {
            return Err(bad("none of these parts knows a second place: only pieces that were laid out to print do"));
        }
        let now = all.iter().filter(|p| p.home.is_some_and(|h| h.together)).count();
        let together = arg::<bool>(args, "together")?.unwrap_or(2 * now < all.len());
        let go: Vec<Id> = all.iter().filter(|p| p.home.is_some_and(|h| h.together != together)).map(|p| p.id).collect();
        // Pieces of one thing go together to where that thing is now.
        let by: Vec<DMat4> = go.iter().map(|id| {
            let group = self.doc.part(*id).and_then(|p| p.group);
            let kin: Vec<_> = self.doc.parts.iter().filter(|p| p.group.is_some() && p.group == group && p.home.is_some()).collect();
            crate::scene::moved_as_one(&kin)
        }).collect();
        for (id, by) in go.iter().zip(&by) {
            if let Some(p) = self.doc.part_mut(*id) {
                p.go_home(by);
            }
        }
        Ok(json!({"together": together, "moved": go.len()}))
    }

    fn assembly_sheet(&mut self, args: &Value) -> Result<Value> {
        let path: PathBuf = need::<String>(args, "path")?.into();
        if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("html")) {
            return Err(bad("`path` must end in .html"));
        }
        let russian = match arg::<String>(args, "language")?.as_deref() {
            None | Some("en") => false,
            Some("ru") => true,
            Some(s) => return Err(bad(format!("`{s}` is not a language of the page; use en or ru"))),
        };
        let words: [&str; 9] = if russian {
            ["Лист сборки", "Номер", "Деталь", "Размер, мм", "Количество", "Купить", "Детали раздвинуты. Номера те же, что в списке.", "Сделано в Mechwright Studio", "Готово"]
        } else {
            ["Assembly sheet", "Number", "Part", "Size, mm", "Count", "To buy", "The parts are pulled apart. The numbers are those in the list.", "Made with Mechwright Studio", "Done"]
        };
        let ids: Vec<Id> = match arg(args, "ids")? {
            Some(ids) => ids,
            None => self.doc.parts.iter().filter(|p| p.visible).map(|p| p.id).collect(),
        };
        // Where each belongs, whatever lies on the plate now.
        let mut parts = Vec::new();
        for id in &ids {
            let p = self.part(*id)?;
            let pose = match p.home {
                Some(h) if !h.together => h.place.matrix(),
                _ => self.doc.pose(p),
            };
            parts.push((p.clone(), self.solid(p)?.transformed(&pose)));
        }
        if parts.is_empty() {
            return Err(bad("there is nothing to show"));
        }
        let first = &parts[0].0;
        let title = arg::<String>(args, "title")?.filter(|t| !t.trim().is_empty()).unwrap_or_else(|| self.doc.groups.iter().find(|g| Some(g.id) == first.group).map_or_else(|| first.name.clone(), |g| g.name.clone()));
        // Equal parts share a number.
        struct Row {
            name: String,
            size: [f64; 3],
            volume: f64,
            count: usize,
            bought: bool,
        }
        let mut rows: Vec<Row> = Vec::new();
        let mut number = Vec::new();
        for (p, s) in &parts {
            let own = self.solid(p)?;
            let (lo, hi) = own.bounds();
            let mut size = (hi - lo).to_array();
            size.sort_by(|a, b| b.total_cmp(a));
            let volume = s.volume();
            let same = |r: &Row| r.name == p.name && (r.volume - volume).abs() < 1e-3 * volume && r.size.iter().zip(size).all(|(a, b)| (a - b).abs() < 0.05);
            match rows.iter_mut().position(|r| same(r)) {
                Some(i) => {
                    rows[i].count += 1;
                    number.push(i + 1);
                }
                None => {
                    rows.push(Row { name: p.name.clone(), size, volume, count: 1, bought: p.shape.is_bought() });
                    number.push(rows.len());
                }
            }
        }
        let mut meshes: Vec<_> = parts.iter().map(|(p, s)| (s.mesh(), p.color)).collect();
        super::more::explode(&mut meshes, arg::<f64>(args, "explode")?.unwrap_or(0.5).clamp(0.0, 5.0));
        let view = View { width: 1400, height: 1000, ..View::default() };
        let (pixels, seen) = render_marked(&meshes, &view, [255; 3]);
        let picture = base64(&png(&pixels, view.width, view.height));
        let mut labels = String::new();
        for (at, n) in seen.iter().zip(&number) {
            if let Some([x, y]) = at {
                let _ = write!(labels, "<g transform=\"translate({x} {y})\"><circle r=\"17\"/><text>{n}</text></g>");
            }
        }
        let tenth = |v: f64| (v * 10.0).round() / 10.0;
        let list = |bought: bool| {
            rows.iter().enumerate().filter(|(_, r)| r.bought == bought).fold(String::new(), |mut s, (i, r)| {
                let _ = write!(s, "<tr><td>{}</td><td>{}</td><td>{} × {} × {}</td><td>{}</td><td class=\"box\"></td></tr>\n", i + 1, plain(&r.name), tenth(r.size[0]), tenth(r.size[1]), tenth(r.size[2]), r.count);
                s
            })
        };
        let head = format!("<tr><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th></tr>", words[1], words[2], words[3], words[4], words[8]);
        // What goes into the parts has no number: it is not in the picture.
        let mut inside = Vec::new();
        parts.iter().for_each(|(p, _)| bought::add(&mut inside, &p.bought()));
        let bought = inside.iter().fold(list(true), |mut s, b| {
            let name = if russian { b.kind.russian() } else { b.kind.name() };
            let _ = write!(s, "<tr><td></td><td>{name}</td><td>{}</td><td>{}</td><td class=\"box\"></td></tr>\n", b.size(), b.count);
            s
        });
        let bought = if bought.is_empty() { String::new() } else { format!("<h2>{}</h2>\n<table>{head}\n{bought}</table>\n", words[5]) };
        let page = format!(
            "<!DOCTYPE html>\n<html lang=\"{}\"><head><meta charset=\"utf-8\"><title>{title}: {}</title><style>{STYLE}</style></head>\n<body><h1>{title}</h1>\n<p>{}</p>\n<svg viewBox=\"0 0 {w} {h}\"><image width=\"{w}\" height=\"{h}\" href=\"data:image/png;base64,{picture}\"/>{labels}</svg>\n<table>{head}\n{}</table>\n{bought}<footer>{}</footer></body></html>\n",
            if russian { "ru" } else { "en" }, words[0], words[6], list(false), words[7], title = plain(&title), w = view.width, h = view.height,
        );
        export::write_atomic(&path, page.as_bytes())?;
        Ok(json!({"path": path, "parts": parts.len(), "kinds": rows.len(), "bytes": page.len()}))
    }
}

/// How the page looks: black on white, for paper.
const STYLE: &str = "body{font:15px/1.5 system-ui,sans-serif;color:#111;background:#fff;max-width:900px;margin:24px auto;padding:0 16px}h1{margin:0}svg{width:100%;border:1px solid #ccc;border-radius:6px}circle{fill:#fff;stroke:#111;stroke-width:2}text{font:bold 17px system-ui,sans-serif;text-anchor:middle;dominant-baseline:central}table{border-collapse:collapse;width:100%;margin:12px 0}th,td{text-align:left;padding:5px 8px;border-bottom:1px solid #ccc}tr{break-inside:avoid}.box::before{content:'';display:inline-block;width:13px;height:13px;border:1.5px solid #111;border-radius:3px}footer{color:#666;font-size:12px;margin:16px 0}";

fn plain(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

