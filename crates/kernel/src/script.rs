//! Build scripts: a design written down as the tool calls that make it.
//!
//! A script is plain text, one statement a line:
//!
//! ```text
//! # A tray with a bolt through its floor.
//! wall = 2
//! tray = add_box width=60 depth=40 height=wall*10 wall=wall name="tray"
//! bolt = add_fastener size="M3" length=8 position=[0, 0, wall]
//! cut_fastener_holes bolt=bolt.id targets=[tray.id]
//! ```
//!
//! - `name = expression` keeps a value (a number, text, a list…).
//! - `tool key=value key=value` calls an API tool; `name = tool …` also
//!   keeps what the tool returned, so later lines can use `name.id`.
//! - Values are expressions: numbers, `"text"`, `true`, `false`, `null`,
//!   `[lists]`, `{key: value}`, names, `a.b` and `a[0]`, `+ - * /`,
//!   brackets, and the functions `sin cos tan asin acos atan sqrt abs
//!   round floor ceil min max` (angles in degrees) and the constant `pi`.
//! - `#` starts a comment. A line ending in `\` continues on the next.
//!
//! The module knows nothing about the tools themselves: the caller passes
//! a function that runs one.

use std::collections::HashMap;

use serde_json::{Map, Number, Value};

use crate::{KernelError, Result};

fn fail<T>(line: usize, why: impl std::fmt::Display) -> Result<T> {
    Err(KernelError::InvalidDimension(format!("script line {line}: {why}")))
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Str(String),
    Name(String),
    /// One of `= + - * / ( ) [ ] { } , . :`.
    Sym(char),
}

fn lex(text: &str) -> std::result::Result<Vec<Tok>, String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == '#' {
            break;
        } else if c == '"' {
            // Text follows JSON's rules, so the JSON reader does the escapes.
            let start = i;
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                if chars[i] == '\\' {
                    i += 1;
                }
                i += 1;
            }
            if i >= chars.len() {
                return Err("a text value is missing its closing quote".into());
            }
            i += 1;
            let raw: String = chars[start..i].iter().collect();
            let s: String = serde_json::from_str(&raw).map_err(|e| format!("bad text value {raw}: {e}"))?;
            out.push(Tok::Str(s));
        } else if c.is_ascii_digit() || (c == '.' && chars.get(i + 1).is_some_and(char::is_ascii_digit)) {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            // An exponent, as in 1e-3.
            if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
                let mut j = i + 1;
                if j < chars.len() && (chars[j] == '+' || chars[j] == '-') {
                    j += 1;
                }
                if j < chars.len() && chars[j].is_ascii_digit() {
                    while j < chars.len() && chars[j].is_ascii_digit() {
                        j += 1;
                    }
                    i = j;
                }
            }
            let raw: String = chars[start..i].iter().collect();
            out.push(Tok::Num(raw.parse().map_err(|_| format!("`{raw}` is not a number"))?));
        } else if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            out.push(Tok::Name(chars[start..i].iter().collect()));
        } else if "=+-*/()[]{},.:".contains(c) {
            out.push(Tok::Sym(c));
            i += 1;
        } else {
            return Err(format!("unexpected character `{c}`"));
        }
    }
    Ok(out)
}

fn number(v: f64) -> std::result::Result<Value, String> {
    if !v.is_finite() {
        return Err("a calculation did not give a finite number (division by zero?)".into());
    }
    // Whole numbers stay whole, so ids and counts are accepted as integers.
    if v.fract() == 0.0 && v.abs() < 9.0e15 {
        return Ok(Value::Number(Number::from(v as i64)));
    }
    Number::from_f64(v).map(Value::Number).ok_or_else(|| "not a number".to_string())
}

struct Parser<'a> {
    toks: &'a [Tok],
    at: usize,
    vars: &'a HashMap<String, Value>,
    /// How many brackets and signs deep: each is a call on the stack, and
    /// a stack that runs out ends the program, unsaved work and all.
    depth: usize,
}

type Parsed<T> = std::result::Result<T, String>;

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.at)
    }

    fn sym(&mut self, c: char) -> bool {
        if self.peek() == Some(&Tok::Sym(c)) {
            self.at += 1;
            return true;
        }
        false
    }

    fn expect(&mut self, c: char) -> Parsed<()> {
        if self.sym(c) { Ok(()) } else { Err(format!("expected `{c}`")) }
    }

    fn num(v: &Value, what: &str) -> Parsed<f64> {
        v.as_f64().ok_or_else(|| format!("{what} needs numbers, but got {v}"))
    }

    /// `a + b - c`
    fn expr(&mut self) -> Parsed<Value> {
        let mut left = self.term()?;
        loop {
            if self.sym('+') {
                let right = self.term()?;
                left = match (&left, &right) {
                    (Value::String(a), b) => Value::String(format!("{a}{}", text(b))),
                    (a, Value::String(b)) => Value::String(format!("{}{b}", text(a))),
                    (Value::Array(a), Value::Array(b)) => Value::Array(a.iter().chain(b).cloned().collect()),
                    _ => number(Self::num(&left, "`+`")? + Self::num(&right, "`+`")?)?,
                };
            } else if self.sym('-') {
                let right = self.term()?;
                left = number(Self::num(&left, "`-`")? - Self::num(&right, "`-`")?)?;
            } else {
                return Ok(left);
            }
        }
    }

    /// `a * b / c`
    fn term(&mut self) -> Parsed<Value> {
        let mut left = self.unary()?;
        loop {
            if self.sym('*') {
                let right = self.unary()?;
                left = number(Self::num(&left, "`*`")? * Self::num(&right, "`*`")?)?;
            } else if self.sym('/') {
                let right = self.unary()?;
                left = number(Self::num(&left, "`/`")? / Self::num(&right, "`/`")?)?;
            } else {
                return Ok(left);
            }
        }
    }

    fn deeper(&mut self) -> Parsed<()> {
        self.depth += 1;
        if self.depth > 200 { Err("too many brackets inside each other".into()) } else { Ok(()) }
    }

    fn unary(&mut self) -> Parsed<Value> {
        if self.sym('-') {
            self.deeper()?;
            let v = self.unary()?;
            self.depth -= 1;
            return number(-Self::num(&v, "`-`")?);
        }
        self.postfix()
    }

    /// `a.b`, `a[0]`
    fn postfix(&mut self) -> Parsed<Value> {
        let mut v = self.atom()?;
        loop {
            if self.sym('.') {
                let Some(Tok::Name(field)) = self.peek().cloned() else { return Err("expected a name after `.`".into()) };
                self.at += 1;
                v = v.get(&field).cloned().ok_or_else(|| format!("there is no `{field}` in {}", brief(&v)))?;
            } else if self.sym('[') {
                let index = self.expr()?;
                self.expect(']')?;
                v = match &index {
                    Value::String(k) => v.get(k).cloned(),
                    i => v.get(Self::num(i, "an index")? as usize).cloned(),
                }
                .ok_or_else(|| format!("there is no item {index} in {}", brief(&v)))?;
            } else {
                return Ok(v);
            }
        }
    }

    fn atom(&mut self) -> Parsed<Value> {
        self.deeper()?;
        let v = self.atom_inner();
        self.depth -= 1;
        v
    }

    fn atom_inner(&mut self) -> Parsed<Value> {
        let Some(tok) = self.peek().cloned() else { return Err("a value is missing".into()) };
        self.at += 1;
        match tok {
            Tok::Num(n) => number(n),
            Tok::Str(s) => Ok(Value::String(s)),
            Tok::Sym('(') => {
                let v = self.expr()?;
                self.expect(')')?;
                Ok(v)
            }
            Tok::Sym('[') => {
                let mut items = Vec::new();
                while !self.sym(']') {
                    items.push(self.expr()?);
                    if !self.sym(',') {
                        self.expect(']')?;
                        break;
                    }
                }
                Ok(Value::Array(items))
            }
            Tok::Sym('{') => {
                let mut map = Map::new();
                while !self.sym('}') {
                    let key = match self.peek().cloned() {
                        Some(Tok::Name(k) | Tok::Str(k)) => k,
                        _ => return Err("expected a key inside `{ }`".into()),
                    };
                    self.at += 1;
                    self.expect(':')?;
                    map.insert(key, self.expr()?);
                    if !self.sym(',') {
                        self.expect('}')?;
                        break;
                    }
                }
                Ok(Value::Object(map))
            }
            Tok::Name(name) => match name.as_str() {
                "true" => Ok(Value::Bool(true)),
                "false" => Ok(Value::Bool(false)),
                "null" => Ok(Value::Null),
                "pi" => number(std::f64::consts::PI),
                _ if self.peek() == Some(&Tok::Sym('(')) && !self.vars.contains_key(&name) => {
                    self.at += 1;
                    let mut args = Vec::new();
                    while !self.sym(')') {
                        let v = self.expr()?;
                        args.push(Self::num(&v, &format!("`{name}`"))?);
                        if !self.sym(',') {
                            self.expect(')')?;
                            break;
                        }
                    }
                    function(&name, &args)
                }
                _ => self.vars.get(&name).cloned().ok_or_else(|| format!("`{name}` has not been given a value yet")),
            },
            Tok::Sym(c) => Err(format!("unexpected `{c}`")),
        }
    }
}

fn function(name: &str, a: &[f64]) -> Parsed<Value> {
    let one = || if a.len() == 1 { Ok(a[0]) } else { Err(format!("`{name}` takes one number")) };
    number(match name {
        "sin" => one()?.to_radians().sin(),
        "cos" => one()?.to_radians().cos(),
        "tan" => one()?.to_radians().tan(),
        "asin" => one()?.asin().to_degrees(),
        "acos" => one()?.acos().to_degrees(),
        "atan" => one()?.atan().to_degrees(),
        "sqrt" => one()?.sqrt(),
        "abs" => one()?.abs(),
        "round" => one()?.round(),
        "floor" => one()?.floor(),
        "ceil" => one()?.ceil(),
        "min" if !a.is_empty() => a.iter().copied().fold(f64::INFINITY, f64::min),
        "max" if !a.is_empty() => a.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        _ => return Err(format!("`{name}` is not a function; there are sin, cos, tan, asin, acos, atan, sqrt, abs, round, floor, ceil, min and max")),
    })
}

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn brief(v: &Value) -> String {
    let s = v.to_string();
    if s.chars().count() > 60 { format!("{}…", s.chars().take(60).collect::<String>()) } else { s }
}

/// One finished statement of a script.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub line: usize,
    /// The tool that ran, or `None` for a plain `name = value`.
    pub tool: Option<String>,
    pub result: Value,
}

/// Run a script. `is_tool` says whether a word names a tool; `call` runs
/// one. The first error stops the script and names its line; undoing what
/// ran before it is the caller's job.
pub fn run(source: &str, is_tool: &dyn Fn(&str) -> bool, call: &mut dyn FnMut(&str, &Value) -> Result<Value>) -> Result<Vec<Step>> {
    let mut vars: HashMap<String, Value> = HashMap::new();
    let mut steps = Vec::new();
    let mut pending = String::new();
    let mut first_line = 0;
    for (n, raw) in source.lines().enumerate() {
        if pending.is_empty() {
            first_line = n + 1;
        }
        let trimmed = raw.trim_end();
        if let Some(head) = trimmed.strip_suffix('\\') {
            pending.push_str(head);
            pending.push(' ');
            continue;
        }
        pending.push_str(trimmed);
        let statement = std::mem::take(&mut pending);
        let line = first_line;
        let toks = lex(&statement).or_else(|e| fail(line, e))?;
        if toks.is_empty() {
            continue;
        }
        // `name = …` keeps the value of what follows.
        let (target, rest) = match toks.as_slice() {
            [Tok::Name(name), Tok::Sym('='), rest @ ..] => (Some(name.clone()), rest),
            rest => (None, rest),
        };
        if let Some(name) = &target {
            if is_tool(name) {
                return fail(line, format!("`{name}` is the name of a tool and cannot hold a value"));
            }
        }
        let is_call = match rest {
            [Tok::Name(word)] => is_tool(word),
            [Tok::Name(word), Tok::Name(_), Tok::Sym('='), ..] => is_tool(word),
            _ => false,
        };
        if !is_call {
            let Some(name) = target else {
                let word = match rest.first() {
                    Some(Tok::Name(w)) => format!("`{w}` is not a tool"),
                    _ => "this line is neither `name = value` nor a tool call".to_string(),
                };
                return fail(line, word);
            };
            let mut p = Parser { toks: rest, at: 0, vars: &vars, depth: 0 };
            let value = p.expr().or_else(|e| fail(line, e))?;
            if p.at != rest.len() {
                return fail(line, "there is something left over after the value");
            }
            vars.insert(name, value.clone());
            steps.push(Step { line, tool: None, result: value });
            continue;
        }
        let Tok::Name(tool) = &rest[0] else { unreachable!() };
        let mut args = Map::new();
        let mut p = Parser { toks: rest, at: 1, vars: &vars, depth: 0 };
        while p.at < rest.len() {
            let Some(Tok::Name(key)) = p.peek().cloned() else { return fail(line, "expected `key=value`") };
            p.at += 1;
            if !p.sym('=') {
                return fail(line, format!("expected `=` after `{key}`"));
            }
            let value = p.expr().or_else(|e| fail(line, format!("{key}: {e}")))?;
            args.insert(key, value);
        }
        let result = call(tool, &Value::Object(args)).or_else(|e| fail(line, format!("{tool}: {e}")))?;
        if let Some(name) = target {
            vars.insert(name, result.clone());
        }
        steps.push(Step { line, tool: Some(tool.clone()), result });
    }
    if !pending.trim().is_empty() {
        return fail(first_line, "the last line ends in `\\` but nothing follows");
    }
    Ok(steps)
}

/// One tool call written as a script line.
pub fn line(tool: &str, args: &Value) -> String {
    let mut out = tool.to_string();
    if let Some(map) = args.as_object() {
        for (key, value) in map {
            if value.is_null() {
                continue;
            }
            out.push(' ');
            out.push_str(key);
            out.push('=');
            out.push_str(&value.to_string());
        }
    }
    out
}

/// A whole script from recorded calls, with a heading comment.
pub fn write(title: &str, calls: &[(String, Value)]) -> String {
    let mut out = format!("# {title}\n# Mechwright Studio build script. Run it on an empty project to rebuild the design.\n\n");
    for (tool, args) in calls {
        out.push_str(&line(tool, args));
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tools(name: &str) -> bool {
        matches!(name, "add_box" | "combine" | "list_parts")
    }

    #[test]
    fn values_calls_and_results() {
        let mut seen = Vec::new();
        let src = "# demo\nwall = 2\nsize = [wall * 10, 40 / 2, sqrt(16)]\n\
                   tray = add_box width=size[0] depth=size[1] \\\n   height=size[2] name=\"tray \" + wall\n\
                   list_parts\ncombine ids=[tray.id, 7] op=\"cut\" # trailing comment\n";
        let steps = run(src, &tools, &mut |tool, args| {
            seen.push((tool.to_string(), args.clone()));
            Ok(json!({"id": seen.len()}))
        })
        .unwrap();
        assert_eq!(steps.len(), 5);
        assert_eq!(seen[0], ("add_box".into(), json!({"width": 20, "depth": 20, "height": 4, "name": "tray 2"})));
        assert_eq!(seen[1], ("list_parts".into(), json!({})));
        assert_eq!(seen[2], ("combine".into(), json!({"ids": [1, 7], "op": "cut"})));
        assert_eq!(steps[3].line, 6);
    }

    #[test]
    fn errors_name_the_line() {
        let run_it = |src: &str| run(src, &tools, &mut |_, _| Ok(json!({}))).unwrap_err().to_string();
        assert!(run_it("a = 1\nb = a + c").contains("line 2"));
        assert!(run_it("explode size=3").contains("not a tool"));
        assert!(run_it("add_box = 3").contains("name of a tool"));
        assert!(run_it("x = 1 / 0").contains("finite"));
        let failing = run("add_box width=1", &tools, &mut |_, _| Err(KernelError::InvalidDimension("depth is required".into()))).unwrap_err().to_string();
        assert!(failing.contains("line 1") && failing.contains("depth is required"));
    }

    #[test]
    fn recorded_lines_read_back() {
        let args = json!({"size": "M3", "position": [0, 0, 2.5], "name": "a \"b\"", "skip": null});
        let text = line("add_box", &args);
        let mut got = None;
        run(&text, &tools, &mut |_, a| {
            got = Some(a.clone());
            Ok(json!({}))
        })
        .unwrap();
        assert_eq!(got.unwrap(), json!({"size": "M3", "position": [0, 0, 2.5], "name": "a \"b\""}));
    }
}
