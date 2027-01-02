//! Test prints in the command API: the pieces, and what they measured
//! compared with what was calculated.

use serde_json::{Value, json};

use super::{Session, ToolSpec, arg, bad, need, parse_color, round, schema};
use crate::materials::{self, Material};
use crate::scene::Id;
use crate::shape::{Fill, Shape, Transform};
use crate::springs::Stuff;
use crate::trials::{self, Reading, Test};
use crate::Result;

const PIECES: [Test; 3] = [Test::Bend, Test::Break, Test::Slide];

pub(super) fn tools() -> Vec<ToolSpec> {
    let t = |name, description, input_schema, read_only| ToolSpec { name, description, input_schema, read_only };
    let mut add = schema(&[
        ("test", "string", "`bend`: a strip, for the stiffness. `break`: two bars, one printed lying and one standing, for the strength along and between the layers. `slide`: a rail and a block, for the friction.", true),
        ("material", "string", "Material it is printed in. Default: the one set for the printer.", false),
        ("position", "vec3", "Where the middle goes, [x, y, z] in mm. Default [0, 0, 0].", false),
        ("color", "string", "Display colour as #rrggbb.", false),
    ]);
    add["properties"]["test"]["enum"] = json!(PIECES.map(Test::id));
    let mut compare = schema(&[
        ("test", "string", "`bend`, `break` (the lying bar), `layers` (the standing bar), `slide`, or `spring` for any spring part.", true),
        ("material", "string", "Material the piece was printed in. Default: the one set for the printer. A spring has its own.", false),
        ("weight", "number", "`bend` and `spring`: the weight that was hung or laid on, g. `break` and `layers`: the most the scale showed, g.", false),
        ("moved", "number", "`bend` and `spring`: how much further it went with the weight than without, mm; degrees for a spring that is twisted.", false),
        ("raised", "number", "`slide`: how high the end of the rail was when the block began to slide, mm.", false),
        ("thickness", "number", "The real thickness, measured with calipers, mm: of the strip, or of the bar at its thin place the way it is bent. Makes the answer much surer.", false),
        ("length", "number", "`bend`: from the edge of the table to the weight, mm. Default: as drawn.", false),
        ("spring", "integer", "`spring`: the id of the spring part.", false),
        ("arm", "number", "`spring` that is twisted: how far from its axis the weight pulls, mm. Default 50.", false),
    ]);
    compare["properties"]["test"]["enum"] = json!(Test::ALL.map(Test::id));
    vec![
        t("add_test_print", "Add small pieces that show by hand how stiff, strong or slippery a print of this material really is. Print them solid (100 % infill), as they lie, then give what was measured to compare_test_print. For the gaps between parts use add_fit_test.", add, false),
        t("compare_test_print", "Compare what a test print or a spring did with what is calculated for it. Without measured values: which weight to use and what to expect. With them: how many times the usual stiffness, strength or friction was found, how sure that is, and the material's value that follows. The user keeps it for all later calculations in the window (Print, Compare with a test print). Changes nothing.", compare, true),
    ]
}

pub(super) fn choices(field: &str) -> Vec<String> {
    if field == "material" { materials::library().iter().map(|m| m.id.clone()).collect() } else { Vec::new() }
}

/// The values as they were shipped: a second measurement must not be
/// compared with the first.
fn usual(id: &str) -> Result<&'static Material> {
    materials::require(id)?;
    materials::shipped().iter().find(|m| m.id == id).ok_or(crate::KernelError::Empty)
}

impl Session {
    pub(super) fn dispatch_trials(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        Some(match tool {
            "add_test_print" => self.add_test_print(args),
            "compare_test_print" => self.compare_test_print(args),
            _ => return None,
        })
    }

    fn tried_in(&self, args: &Value) -> Result<&'static Material> {
        usual(arg::<String>(args, "material")?.as_deref().unwrap_or(&self.printer.material).trim())
    }

    fn add_test_print(&mut self, args: &Value) -> Result<Value> {
        let test = Test::parse(&need::<String>(args, "test")?)?;
        if !PIECES.contains(&test) {
            return Err(bad("`test` is bend, break or slide; the bars for `layers` come with `break`"));
        }
        let m = self.tried_in(args)?;
        if test == Test::Break {
            // Says so when the material cannot be broken this way.
            trials::compare(test, m, &Reading::default())?;
        }
        let at = arg::<[f64; 3]>(args, "position")?.unwrap_or_default();
        let color = arg::<String>(args, "color")?.as_deref().map(parse_color).transpose()?;
        let mut ids = Vec::new();
        for (name, solid) in trials::pieces(test, m)? {
            let id = self.doc.add(Shape::Fixed(solid.mesh().into()), Fill::Solid, Transform::at(at));
            if let Some(p) = self.doc.part_mut(id) {
                p.name = name.into();
                p.material = Some(m.id.clone());
                if let Some(c) = color {
                    p.color = c;
                }
            }
            ids.push(id);
        }
        if ids.len() > 1 {
            self.doc.group_parts(&ids, "Test print");
        }
        let how = match test {
            Test::Bend => "Hold the pad on a table so that the strip stands out over the edge. Measure how high its end is, hang the weight in the hole, measure again: `moved` is the difference.",
            Test::Slide => "Lay the rail on its wide side and the block on it, sides that were upright on each other, a coin on top. Raise one end slowly, tapping the table, until the block slides: `raised` is the height of that end.",
            _ => "Hold the foot down on a table. Hook a luggage scale in the hole and pull slowly to the side, the way the bar is thin, until it gives way: `weight` is the most the scale showed. Wear glasses. The lying bar is `break`, the standing one `layers`.",
        };
        let mut out = json!({"parts": ids, "material": m.id, "print": "Solid: 100 % infill, as they lie, no supports.", "how_to": how});
        let tests = if test == Test::Break { vec![Test::Break, Test::Layers] } else { vec![test] };
        out["expected"] = tests.into_iter().map(|t| trials::compare(t, m, &Reading::default()).map(|f| json!({"test": t.id(), "weight_g": f.weight.map(round), "expected": round(f.expected), "unit": f.unit}))).collect::<Result<Vec<_>>>()?.into();
        Ok(out)
    }

    fn compare_test_print(&mut self, args: &Value) -> Result<Value> {
        let test = Test::parse(&need::<String>(args, "test")?)?;
        let read = Reading { weight: arg(args, "weight")?, moved: arg(args, "moved")?, raised: arg(args, "raised")?, thickness: arg(args, "thickness")?, length: arg(args, "length")? };
        let mut out = json!({"test": test.id()});
        let (m, f) = if test == Test::Spring {
            let id = arg::<Id>(args, "spring")?.ok_or_else(|| bad("say which `spring`: the id of a spring part"))?;
            let part = self.part(id)?;
            let Shape::Spring(spec) = &part.shape else { return Err(bad(format!("part {id} is not a spring made here (add_coil_spring and others)"))) };
            if spec.bought() {
                return Err(bad("this spring is bought: its maker says how stiff it is, and a test says nothing about a printing material"));
            }
            let m = usual(part.material.as_deref().unwrap_or("petg"))?;
            let stuff = Stuff::printed(m);
            let arm = if spec.kind.twists() { Some(crate::positive("`arm`", arg::<f64>(args, "arm")?.unwrap_or(50.0))?) } else { None };
            out["part"] = json!(id);
            out["part_name"] = json!(part.name);
            if let Some(a) = arm {
                out["arm_mm"] = json!(round(a));
            }
            (m, trials::spring(|moved| spec.load_at(moved, &stuff), if spec.travel > 0.0 { spec.travel } else { 1.0 }, arm, &read)?)
        } else {
            let m = self.tried_in(args)?;
            (m, trials::compare(test, m, &read)?)
        };
        out["material"] = json!(m.id);
        out["material_name"] = json!(m.name);
        out["expected"] = json!(round(f.expected));
        out["unit"] = json!(f.unit);
        if let Some(w) = f.weight {
            out["weight_g"] = json!(round(w));
        }
        out["sure_percent"] = json!((f.sure * 100.0).ceil());
        let Some(times) = f.times else {
            out["note"] = json!("Not measured yet: this is what to expect with this weight.");
            return Ok(out);
        };
        out["measured"] = json!(match test {
            Test::Slide => read.raised,
            Test::Break | Test::Layers => read.weight,
            _ => read.moved,
        });
        out["times_usual"] = json!(round(times));
        out["as_expected"] = json!((times - 1.0).abs() <= f.sure);
        out["doubts"] = json!(f.doubts);
        if let Some(own) = f.keep(test) {
            let new = own.apply(m);
            let (what, from, to) = match test {
                Test::Bend | Test::Spring => ("stiffness_mpa", m.tensile_modulus_mpa, new.tensile_modulus_mpa),
                Test::Break => ("strength_mpa", m.tensile_strength_mpa, new.tensile_strength_mpa),
                Test::Layers => ("strength_between_layers_mpa", m.tensile_strength_mpa * m.layer_adhesion_factor, new.tensile_strength_mpa * new.layer_adhesion_factor),
                Test::Slide => ("friction", trials::USUAL_FRICTION, new.friction.unwrap_or(trials::USUAL_FRICTION)),
            };
            out["value"] = json!({"what": what, "usual": round(from), "yours": round(to)});
            out["keep"] = json!(own);
        }
        Ok(out)
    }
}
