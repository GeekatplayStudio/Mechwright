//! Fits in the command API: the table of gaps, the check whether a design
//! suits a printer and material, setting its gaps again, and the test
//! piece. Also the `fit` input that every tool with a gap takes.

use serde_json::{Value, json};

use super::{Field, Session, ToolSpec, arg, bad, need, parse_color, round, schema};
use crate::fits::{self, By, Conditions, Cut, CutShape, Fit, FitNote, How, Kind, Made, Place, State};
use crate::scene::{Document, Id, to_transform};
use crate::shape::{Child, Fill, Shape, Transform};
use crate::{KernelError, Result};

const PRINTER: [Field; 4] = [
    ("nozzle", "number", "Nozzle diameter, mm. Default 0.4, or the printer set in the program.", false),
    ("layer_height", "number", "Layer height, mm. Default 0.2, or as set in the program.", false),
    ("material", "string", "Material of the parts that have none of their own. Default pla, or as set in the program.", false),
    ("correction", "number", "Own correction from a test piece, mm per side, added to every gap. Default 0, or as set in the program.", false),
];

fn with_printer(own: &[Field]) -> Value {
    let mut all = own.to_vec();
    all.extend_from_slice(&PRINTER);
    schema(&all)
}

pub(super) fn tools() -> Vec<ToolSpec> {
    let t = |name, description, input_schema, read_only| ToolSpec { name, description, input_schema, read_only };
    vec![
        t("fit_clearance", "How much space to leave between two printed parts for each kind of fit: press, snug, slide, loose and printed-in-place, per side, for a nozzle, layer height and material. With `diameter`, also the hole to draw around a bought shaft or bolt of that size.", with_printer(&[
            ("diameter", "number", "Diameter of a bought shaft, pin or bolt that goes into a printed hole, mm.", false),
        ]), true),
        t("fit_report", "Every place in the design that has a fit: gear teeth, shaft holes, printed threads, screw holes, ball sockets, mechanisms, lids, pockets and plug openings. For each: the kind of fit, the gap it has, the gap this printer and material need, and whether it can be adjusted. Also the parts whose gaps are not known, and what shrinkage does. Changes nothing.", with_printer(&[
            ("ids", "ids", "Parts to look at. Default: all.", false),
        ]), true),
        t("apply_fits", "Set gaps to what this printer and material need, as one step. Without `places`: every gap that does not suit, except those typed by hand. Named places are always set. Each change is listed with the old and the new gap.", with_printer(&[
            ("ids", "ids", "Only places of these parts.", false),
            ("places", "strings", "Only these places, by the `place` that fit_report gives.", false),
            ("fit", "string", "Give the places this kind of fit. Default: the one each has. Needs `places`.", false),
            ("shaft", "number", "Diameter of the shaft, for shaft holes that have not been told yet, mm. Needs `places`.", false),
            ("gap", "number", "Set this gap instead, mm per side: a number of your own, kept as typed by hand. Needs `places`.", false),
            ("typed", "boolean", "Also change gaps that were typed by hand. Default false.", false),
        ]), false),
        t("add_fit_test", "Add the fit test piece: a plate with a hole and a slot for each gap from 0.10 to 0.50 mm per side, pins printed in the holes, and a tongue for the slots. The smallest number that moves freely gives the own correction. Prints without supports.", schema(&[
            ("position", "vec3", "Where the middle of the plate goes, [x, y, z] in mm. Default [0, 0, 0].", false),
            ("color", "string", "Display colour as #rrggbb.", false),
        ]), false),
    ]
}

/// Tools that take a kind of fit, and the input it stands for (per side).
/// Teeth, threads and bolt holes are not in this list by a number: their
/// input is not a gap per side, so they are set afterwards.
const FITTED: [(&str, &str); 29] = [
    ("split_model", "clearance"),
    ("add_join_test", "clearance"),
    ("add_geneva", "clearance"),
    ("add_pin_hinge", "clearance"),
    ("add_dovetail", "clearance"),
    ("add_box_with_lid", "clearance"),
    ("add_container", "clearance"),
    ("add_case", "clearance"),
    ("add_nozzle", "clearance"),
    ("add_hose_branch", "clearance"),
    ("add_hose_coupling", "clearance"),
    ("add_holder", "clearance"),
    ("add_light_channel", "clearance"),
    ("add_curve_cam", "clearance"),
    ("add_belt_drive", "clearance"),
    ("add_chain_drive", "clearance"),
    ("add_cycloidal_drive", "clearance"),
    ("add_strain_wave_drive", "clearance"),
    ("add_crank", "clearance"),
    ("add_planetary_gearbox", "clearance"),
    ("cut_with_clearance", "clearance"),
    ("cut_connector", "clearance"),
    ("add_ball_joint", "clearance"),
    ("add_snap_hook", "clearance"),
    ("add_gear", ""),
    ("add_gear_pair", ""),
    ("add_planetary_gears", ""),
    ("add_fastener", ""),
    ("cut_fastener_holes", ""),
];

/// Add the `fit` input to the tools that have a gap.
pub(super) fn extend(spec: &mut ToolSpec) {
    if FITTED.iter().any(|f| f.0 == spec.name) {
        spec.input_schema["properties"]["fit"] = json!({"type": "string", "enum": Fit::ALL.map(Fit::id), "description": "Kind of fit, instead of a number for the gap: the gap then comes from the printer and material, and can be set again for another one. See fit_clearance."});
    }
}

pub(super) fn choices(tool: &str, field: &str) -> Vec<String> {
    match (tool, field) {
        ("fit_clearance" | "fit_report" | "apply_fits", "material") => crate::materials::library().iter().map(|m| m.id.clone()).collect(),
        ("apply_fits", "fit") => Fit::ALL.map(|f| f.id().to_owned()).to_vec(),
        _ => super::analysis::choices(tool, field),
    }
}

fn place_row(p: &Place, doc: &Document) -> Value {
    let name = p.parts.first().and_then(|id| doc.part(*id)).map_or(String::new(), |p| p.name.clone());
    let mut v = json!({
        "place": p.id, "what": p.kind.id(), "parts": p.parts, "name": name,
        "fit": p.fit.id(), "from": match p.by { By::Named => "chosen", By::Usual => "usual", By::Typed => "typed" },
        "gap_mm": p.gap.map(round), "wanted_mm": round(p.wanted), "state": p.state.id(), "adjustable": p.adjustable,
    });
    if let Some(d) = p.inside {
        v["inside_mm"] = json!(round(d));
    }
    let why = if p.state == State::Unknown {
        Some("Nobody said how thick the shaft is. Give `shaft` with apply_fits.")
    } else if p.changed {
        Some("The part was changed after it was made; making it anew would undo that.")
    } else if p.kind == Kind::Case {
        Some("The case is a plain solid. Make it again with another `clearance`.")
    } else if p.too_fine {
        Some("The teeth are too small for the room this printer needs. A larger module or a finer nozzle helps.")
    } else {
        None
    };
    if let Some(why) = why {
        v["why"] = json!(why);
    }
    v
}

impl Session {
    /// The printer and material a call is about.
    fn conditions(&self, args: &Value) -> Result<Conditions> {
        let own = self.printer.clone();
        let c = Conditions {
            nozzle: arg(args, "nozzle")?.unwrap_or(own.nozzle),
            layer: arg(args, "layer_height")?.unwrap_or(own.layer),
            material: arg::<String>(args, "material")?.map_or(own.material, |m| m.trim().to_owned()),
            correction: arg(args, "correction")?.unwrap_or(own.correction),
        };
        c.validate()?;
        Ok(c)
    }

    /// Runs a tool. Tools with a gap get it from the kind of fit first, and
    /// what they make is told which fit it has.
    pub(super) fn dispatch(&mut self, tool: &str, args: &Value) -> Result<Value> {
        let Some((_, input)) = FITTED.iter().find(|f| f.0 == tool) else {
            return match self.dispatch_fits(tool, args).or_else(|| self.dispatch_analysis(tool, args)) {
                Some(done) => done,
                None => self.dispatch_plain(tool, args),
            };
        };
        let mut plain = args.clone();
        let fit = plain.as_object_mut().and_then(|o| o.remove("fit")).filter(|v| !v.is_null()).map(|v| v.as_str().map_or_else(|| Err(bad("argument `fit` is a text")), Fit::parse)).transpose()?;
        let given = arg::<f64>(args, if input.is_empty() { "backlash" } else { *input })?;
        // With one number for every printer the set would not turn on some.
        let fit = fit.or((tool == "add_planetary_gears" && given.is_none()).then_some(Fit::Snug));
        if let (Some(fit), false, None) = (fit, input.is_empty(), given) {
            // What is cut or joined decides the material.
            let body = arg::<Id>(args, if tool == "add_ball_joint" { "socket_part" } else { "body" })?;
            let own = if tool == "add_snap_hook" { Some(arg::<String>(args, "material")?.unwrap_or_else(|| "petg".into())) } else { None };
            let material = own.or_else(|| body.and_then(|id| self.doc.part(id)).and_then(|p| p.material.clone()));
            plain[*input] = json!(fits::gap(fit, &self.printer.for_part(material.as_deref())));
        }
        let gap = if input.is_empty() { given } else { arg::<f64>(&plain, input)? };
        let before = match tool {
            "cut_with_clearance" | "cut_connector" => Some(self.doc.clone()),
            _ => None,
        };
        let out = self.dispatch_plain(tool, &plain)?;
        let by = match (fit, given) {
            (Some(_), _) => By::Named,
            (None, Some(_)) => By::Typed,
            (None, None) => By::Usual,
        };
        let id = |v: &Value| v.as_u64();
        match tool {
            "add_gear" => self.tell(&[id(&out["id"])], Kind::Teeth, fit, gap.map(|b| b / 2.0), by)?,
            "add_gear_pair" => self.tell(&[id(&out["driver"]), id(&out["driven"])], Kind::Teeth, fit, gap.map(|b| b / 2.0), by)?,
            "add_planetary_gears" => {
                let gears: Vec<Option<Id>> = out["parts"].as_array().into_iter().flatten().map(|p| id(&p["id"])).collect();
                self.tell(&gears, Kind::Teeth, fit, gap.map(|b| b / 2.0), by)?;
            }
            "add_fastener" => self.tell(&[id(&out["id"])], Kind::Thread, fit, None, by)?,
            "cut_fastener_holes" => {
                let cut: Vec<Option<Id>> = out["cut"].as_array().into_iter().flatten().map(id).collect();
                self.tell(&cut, if arg::<bool>(args, "thread")?.unwrap_or(true) { Kind::Thread } else { Kind::ScrewHole }, fit, None, by)?;
            }
            "add_ball_joint" => {
                let d = crate::scene::BallJoint::default();
                let note = FitNote { place: Kind::Socket.id().into(), fit: fit.unwrap_or(Fit::Snug), gap: gap.unwrap_or(d.clearance), by, inside: Some(arg(args, "diameter")?.unwrap_or(d.diameter)) };
                // The room for the ball is the first shape cut from the body.
                if let Some(Shape::Group { children, .. }) = id(&out["socket_part"]).and_then(|id| self.doc.part_mut(id)).map(|p| &mut p.shape) {
                    if let Some(c) = children.get_mut(1) {
                        c.fits.push(note);
                    }
                }
            }
            "cut_with_clearance" | "cut_connector" => self.keep_cut(tool, &plain, before.as_ref(), fit, gap, by)?,
            _ if !super::drive::can_be_made_again(&plain) => {}
            _ if super::storage::without_gap(tool, &plain) => {}
            _ => self.keep_pieces(tool, &plain, &out, fit, gap, by)?,
        }
        Ok(out)
    }

    /// Write down the fit of the last place of a kind in each of these
    /// parts: the one that was just made.
    fn tell(&mut self, ids: &[Option<Id>], kind: Kind, fit: Option<Fit>, typed: Option<f64>, by: By) -> Result<()> {
        if by == By::Usual {
            return Ok(());
        }
        let printer = self.printer.clone();
        for id in ids.iter().flatten() {
            let places = fits::report(&self.doc, Some(&[*id]), &printer, self.fonts.as_ref());
            let Some(mut p) = places.into_iter().filter(|p| p.kind == kind).next_back() else { continue };
            let gap = match (typed, fit) {
                (Some(gap), _) => gap,
                (None, Some(fit)) => {
                    // Asked again, now that the kind of fit is known.
                    p.fit = fit;
                    self.gap_for(&p, fit, &printer)
                }
                _ => continue,
            };
            self.set_place(&p, fit.unwrap_or(p.fit), gap, by, None)?;
        }
        Ok(())
    }

    /// What a place needs with this kind of fit.
    fn gap_for(&self, p: &Place, fit: Fit, printer: &Conditions) -> f64 {
        let own: Vec<Conditions> = p.parts.iter().filter_map(|id| self.doc.part(*id)).map(|q| printer.for_part(q.material.as_deref())).collect();
        own.iter().map(|c| fits::wanted_at(&self.doc, p, fit, c)).fold(0.0, f64::max)
    }

    fn set_place(&mut self, p: &Place, fit: Fit, gap: f64, by: By, shaft: Option<f64>) -> Result<()> {
        let mut doc = self.doc.clone();
        let remake = |tool: &str, args: &Value| -> Result<Document> {
            let mut s = Session::new(Box::new(crate::text::NoFonts), Vec::new());
            s.dispatch_plain(tool, args)?;
            Ok(s.doc)
        };
        fits::set(&mut doc, p, fit, gap, by, shaft, self.fonts.as_ref(), &remake)?;
        for id in &p.parts {
            if let Some(part) = doc.part(*id) {
                self.solid(part)?;
            }
        }
        self.doc = doc;
        Ok(())
    }

    /// Keep how a mechanism was made, with the parts it is made of.
    fn keep_pieces(&mut self, tool: &str, args: &Value, out: &Value, fit: Option<Fit>, gap: Option<f64>, by: By) -> Result<()> {
        let Some((_, name, kind, usual, number, only)) = fits::PIECE_TOOLS.iter().find(|t| t.0 == tool) else { return Ok(()) };
        // Where it stands and its colour belong to the parts, not the recipe.
        let mut recipe = args.clone();
        for key in ["position", "color"] {
            recipe.as_object_mut().and_then(|o| o.remove(key));
        }
        let gap = gap.unwrap_or(*number);
        recipe[*name] = json!(gap);
        let ids: Vec<Id> = out["parts"].as_array().into_iter().flatten().filter_map(|p| p["id"].as_u64()).collect();
        let Some(set) = ids.first().copied() else { return Ok(()) };
        for (piece, id) in ids.iter().enumerate().filter(|(i, _)| only.is_none_or(|o| o == *i)) {
            let was = fits::measure(&self.solid(self.part(*id)?)?);
            if let Some(part) = self.doc.part_mut(*id) {
                part.made = Some(Made { how: How::Piece { set, tool: tool.to_owned(), args: recipe.clone(), piece }, was });
                if by != By::Usual {
                    part.fits.push(FitNote { place: kind.id().into(), fit: fit.unwrap_or(*usual), gap, by, inside: None });
                }
            }
        }
        Ok(())
    }

    /// Keep what a pocket or opening was cut from, so it can be cut again.
    fn keep_cut(&mut self, tool: &str, args: &Value, before: Option<&Document>, fit: Option<Fit>, gap: Option<f64>, by: By) -> Result<()> {
        let Some(before) = before else { return Ok(()) };
        let body: Id = need(args, "body")?;
        let Some(old) = before.part(body) else { return Ok(()) };
        let inward = before.pose(old).inverse();
        let (shape, kind, usual) = if tool == "cut_with_clearance" {
            let mut around = Vec::new();
            for id in need::<Vec<Id>>(args, "tools")? {
                let Some(t) = before.part(id) else { continue };
                let (shape, fill) = t.body();
                around.push(Child::new(shape, fill, to_transform(&(inward * before.pose(t)))));
            }
            (CutShape::Around(around), Kind::Pocket, (Fit::Slide, 0.2))
        } else {
            let position = glam::DVec3::from_array(need(args, "position")?);
            let direction = glam::DVec3::from_array(arg(args, "direction")?.unwrap_or([0.0, 1.0, 0.0]));
            // A plug opening stands upright in the world: only a body that
            // is not tilted can be cut again in its own axes.
            if (inward.transform_vector3(glam::DVec3::Z) - glam::DVec3::Z).length() > 1e-9 {
                return Ok(());
            }
            let shape = CutShape::Connector { kind: need(args, "kind")?, depth: arg(args, "depth")?.unwrap_or(20.0), position: inward.transform_point3(position).to_array(), direction: inward.transform_vector3(direction).to_array() };
            (shape, Kind::Opening, (Fit::Loose, 0.3))
        };
        self.keep_shape(body, before, shape, kind, fit.unwrap_or(usual.0), gap.unwrap_or(usual.1), by)
    }

    /// Write down one more cut in a body, in the body's own axes.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn keep_shape(&mut self, body: Id, before: &Document, shape: CutShape, kind: Kind, fit: Fit, gap: f64, by: By) -> Result<()> {
        let Some(old) = before.part(body) else { return Ok(()) };
        let cut = Cut { gap, shape };
        let was = fits::measure(&self.solid(self.part(body)?)?);
        // A part that already has cuts gets one more, unless it was changed
        // since: then it is a new body as it stands.
        let known = old.made.clone().filter(|m| self.solid(old).is_ok_and(|s| fits::measured(&s, m)));
        let how = match known.map(|m| m.how) {
            Some(How::Cuts { body, mut cuts }) => {
                cuts.push(cut);
                How::Cuts { body, cuts }
            }
            _ => {
                let (shape, fill) = old.body();
                How::Cuts { body: Box::new(Child::new(shape, fill, Transform::default())), cuts: vec![cut] }
            }
        };
        let count = if let How::Cuts { cuts, .. } = &how { cuts.len() } else { 1 };
        if let Some(part) = self.doc.part_mut(body) {
            part.made = Some(Made { how, was });
            if count == 1 {
                part.fits.clear();
            }
            if by != By::Usual {
                part.fits.push(FitNote { place: format!("{}-{count}", kind.id()), fit, gap, by, inside: None });
            }
        }
        Ok(())
    }

    fn dispatch_fits(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        Some(match tool {
            "fit_clearance" => self.fit_clearance(args),
            "fit_report" => self.fit_report(args),
            "apply_fits" => self.apply_fits(args),
            "add_fit_test" => self.add_fit_test(args),
            _ => return None,
        })
    }

    fn fit_clearance(&self, args: &Value) -> Result<Value> {
        let c = self.conditions(args)?;
        let use_of = |f: Fit| match f {
            Fit::Press => "Pushed together with force and stays: pins, bearings in their seats. Expect to tune it by a test print.",
            Fit::Snug => "Goes together by hand and does not rattle: lids, alignment pegs.",
            Fit::Slide => "Moves freely without play: drawers, sliders, shafts in holes.",
            Fit::Loose => "Drops in with visible play: covers, parts that must never bind.",
            Fit::PrintedInPlace => "Parts printed already assembled that must come free: hinges, chains, gears on their shafts.",
        };
        let round_part = arg::<f64>(args, "diameter")?;
        if round_part.is_some_and(|d| !(d > 0.0 && d <= 500.0)) {
            return Err(bad("`diameter` is more than 0 and at most 500 mm"));
        }
        let rows: Vec<Value> = Fit::ALL
            .iter()
            .map(|f| {
                let mut row = json!({"fit": f.id(), "clearance_per_side_mm": round(fits::gap(*f, &c)), "use": use_of(*f)});
                if let Some(d) = round_part {
                    row["hole_diameter_mm"] = json!(round(d + 2.0 * fits::gap_around_bought(*f, d, &c)));
                }
                row
            })
            .collect();
        Ok(json!({"nozzle": c.nozzle, "layer_height": c.layer, "material": c.material, "correction": c.correction, "fits": rows,
            "note": "Per side: a 10 mm peg with a slide fit goes in a hole of 10 + 2 x clearance. Printers differ; print one test pair before a long print."}))
    }

    fn fit_report(&self, args: &Value) -> Result<Value> {
        let c = self.conditions(args)?;
        let ids = arg::<Vec<Id>>(args, "ids")?;
        for id in ids.iter().flatten() {
            self.part(*id)?;
        }
        let places = fits::report(&self.doc, ids.as_deref(), &c, self.fonts.as_ref());
        let off = |p: &&Place| matches!(p.state, State::Tight | State::Roomy);
        let plain: Vec<Id> = fits::plain_parts(&self.doc).into_iter().filter(|id| ids.as_ref().is_none_or(|ids| ids.contains(id))).collect();
        let mut shrink: Vec<(String, f64, Vec<Id>)> = Vec::new();
        for p in self.doc.parts.iter().filter(|p| p.visible && p.shape.is_printed() && ids.as_ref().is_none_or(|ids| ids.contains(&p.id))) {
            let Some(m) = crate::materials::find(p.material.as_deref().unwrap_or(&c.material)) else { continue };
            let s = fits::shrinkage(m);
            if s < fits::HIGH_SHRINKAGE {
                continue;
            }
            match shrink.iter_mut().find(|x| x.0 == m.id) {
                Some(x) => x.2.push(p.id),
                None => shrink.push((m.id.clone(), s, vec![p.id])),
            }
        }
        Ok(json!({
            "nozzle": c.nozzle, "layer_height": c.layer, "material": c.material, "correction": c.correction,
            "places": places.iter().map(|p| place_row(p, &self.doc)).collect::<Vec<_>>(),
            "to_adjust": places.iter().filter(off).filter(|p| p.adjustable).count(),
            "cannot_adjust": places.iter().filter(off).filter(|p| !p.adjustable).count(),
            "not_known": plain,
            "shrinkage": shrink.iter().map(|(m, s, ids)| json!({"material": m, "percent": s, "scale_for_export": round(100.0 / (100.0 - s)), "parts": ids})).collect::<Vec<_>>(),
            "note": "Gaps are mm per side. Parts in `not_known` are plain solids: nobody wrote down which gaps they have. Shrinkage is not applied to the design; many slicers do that by the filament's setting, so scale in one place only.",
        }))
    }

    fn apply_fits(&mut self, args: &Value) -> Result<Value> {
        let c = self.conditions(args)?;
        let ids = arg::<Vec<Id>>(args, "ids")?;
        let named = arg::<Vec<String>>(args, "places")?;
        let fit = arg::<String>(args, "fit")?.map(|f| Fit::parse(&f)).transpose()?;
        let (shaft, own) = (arg::<f64>(args, "shaft")?, arg::<f64>(args, "gap")?);
        if named.is_none() && (fit.is_some() || shaft.is_some() || own.is_some()) {
            return Err(bad("`fit`, `shaft` and `gap` need `places`; call fit_report for their names"));
        }
        if shaft.is_some_and(|d| !(d > 0.0 && d <= 500.0)) {
            return Err(bad("`shaft` is more than 0 and at most 500 mm"));
        }
        let typed = arg::<bool>(args, "typed")?.unwrap_or(false);
        for id in ids.iter().flatten() {
            self.part(*id)?;
        }
        let all = fits::report(&self.doc, None, &c, self.fonts.as_ref());
        if let Some(missing) = named.iter().flatten().find(|n| !all.iter().any(|p| p.id == **n)) {
            return Err(bad(format!("there is no place `{missing}`; call fit_report")));
        }
        let (mut done, mut left) = (Vec::new(), Vec::new());
        for mut p in all {
            if ids.as_ref().is_some_and(|ids| !p.parts.iter().any(|id| ids.contains(id))) {
                continue;
            }
            let chosen = named.as_ref().is_some_and(|n| n.contains(&p.id));
            if !chosen && (named.is_some() || !matches!(p.state, State::Tight | State::Roomy)) {
                continue;
            }
            if shaft.is_some() && p.kind == Kind::Bore {
                p.inside = shaft;
            }
            let row = place_row(&p, &self.doc);
            let mut skip = |why: &str| left.push(json!({"place": row["place"], "name": row["name"], "what": row["what"], "parts": row["parts"], "gap_mm": row["gap_mm"], "wanted_mm": row["wanted_mm"], "why": why}));
            if !p.adjustable {
                skip(row["why"].as_str().unwrap_or("It cannot be adjusted."));
                continue;
            }
            if p.by == By::Typed && !chosen && !typed {
                skip("Typed by hand. Name the place, or give `typed`, to change it.");
                continue;
            }
            if p.kind == Kind::Bore && p.inside.is_none() {
                skip("Nobody said how thick the shaft is. Give `shaft`.");
                continue;
            }
            let kind = fit.unwrap_or(p.fit);
            let gap = own.unwrap_or_else(|| self.gap_for(&p, kind, &c));
            match self.set_place(&p, kind, gap, if own.is_some() { By::Typed } else { By::Named }, shaft) {
                Ok(()) => done.push(json!({"place": row["place"], "name": row["name"], "what": row["what"], "parts": row["parts"], "fit": kind.id(), "from_mm": row["gap_mm"], "to_mm": round(gap)})),
                Err(e) if chosen && named.as_ref().is_some_and(|n| n.len() == 1) => return Err(e),
                Err(e) => skip(&e.to_string()),
            }
        }
        Ok(json!({"changed": done, "left": left}))
    }

    fn add_fit_test(&mut self, args: &Value) -> Result<Value> {
        let at = arg::<[f64; 3]>(args, "position")?.unwrap_or_default();
        let color = arg::<String>(args, "color")?.as_deref().map(parse_color).transpose()?;
        let mut ids = Vec::new();
        for (name, solid) in fits::test_piece()? {
            let id = self.doc.add(Shape::Fixed(solid.mesh().into()), Fill::Solid, Transform::at(at));
            if let Some(p) = self.doc.part_mut(id) {
                p.name = name.into();
                if let Some(c) = color {
                    p.color = c;
                }
            }
            ids.push(id);
        }
        self.doc.group_parts(&ids, "Fit test");
        let parts: Vec<Value> = ids.iter().filter_map(|id| self.doc.part(*id)).map(|p| json!({"id": p.id, "name": p.name})).collect();
        if parts.len() != ids.len() {
            return Err(KernelError::Empty);
        }
        Ok(json!({"parts": parts, "gaps_mm": fits::TEST_GAPS, "how_to_read": "Turn each pin and slide the tongue into each slot. The smallest number where both move freely is the gap your printer needs, in hundredths of a millimetre."}))
    }
}
