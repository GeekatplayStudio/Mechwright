//! Model Context Protocol server: `mechwright --mcp`.
//!
//! Speaks JSON-RPC 2.0 over stdin/stdout, one message per line, as the MCP
//! stdio transport defines. It runs without a window and holds one project
//! in memory, or works in the one that is open in the window (`desk.rs`);
//! every tool is a call into `gp_kernel::api`, the same code the
//! application uses, so results match what the window would show.

use std::io::{BufRead, Read, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};

use gp_kernel::api::{Session, ToolSpec, tools};

use crate::desk::Desk;
use serde_json::{Value, json};

pub const SERVER_NAME: &str = "mechwright";

/// Protocol revisions this server can speak, newest first.
const PROTOCOLS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// Longest message accepted. A longer line is skipped, not fatal.
const MAX_MESSAGE_BYTES: u64 = 4 * 1024 * 1024;

/// Tools that reach other programs. They live here, not
/// in the kernel, because the kernel knows nothing about windows or apps.
pub fn link_tools() -> Vec<ToolSpec> {
    vec![
        ToolSpec {
            name: "work_in_window",
            description: "Work in the project the user has open in the Mechwright Studio window, together with the user. From then on every tool reads and changes that project: the user sees each change as it is made and can take it back as one step of Undo, and what the user does in between is there at your next call. Use it when the user speaks of what is open or selected, or wants to watch. Starts the application if no window is open. Your own project is put aside and is back after `on`: false. open_project, new_project and save_script are not for the window. Returns the open project's name, its number of parts and what is selected.",
            input_schema: json!({"type": "object", "properties": {
                "on": {"type": "boolean", "description": "false: stop, and go back to your own project. Default true."},
            }, "required": [], "additionalProperties": false}),
            read_only: false,
        },
        ToolSpec {
            name: "selection_in_window",
            description: "The parts the user has selected in the window, or, with `ids`, select these parts to point them out to the user. Needs work_in_window.",
            input_schema: json!({"type": "object", "properties": {
                "ids": {"type": "array", "items": {"type": "integer"}, "description": "Parts to select. Default: leave the selection as it is."},
            }, "required": [], "additionalProperties": false}),
            read_only: false,
        },
        ToolSpec {
            name: "show_in_window",
            description: "Show the project to the user in the Mechwright Studio window. Saves the project first, then asks the open window to load it, or starts the application if none is open. The project must have been saved or opened once (see save_project). The window asks the user before replacing unsaved work of its own. To go on working in front of the user, call work_in_window.",
            input_schema: json!({"type": "object", "properties": {}, "required": [], "additionalProperties": false}),
            read_only: false,
        },
        ToolSpec {
            name: "send_to_meshwright",
            description: "Export the project as 3MF and open it in Meshwright Studio, the Geekatplay mesh checker, for printability checks, repair and slicing. Uses the open Meshwright window if there is one, else starts Meshwright. Returns the path of the exported file.",
            input_schema: json!({"type": "object", "properties": {
                "ids": {"type": "array", "items": {"type": "integer"}, "description": "Parts to send. Default: every visible part."},
                "meshwright_exe": {"type": "string", "description": "Absolute path of the Meshwright program, if it is not installed in a usual place."},
            }, "required": [], "additionalProperties": false}),
            read_only: false,
        },
    ]
}

/// Every tool this program offers: the kernel's and the link tools.
pub fn all_tools() -> Vec<ToolSpec> {
    let mut all = tools();
    all.extend(link_tools());
    all
}

/// Run a tool on a project of this program's own. Errors are sentences for whoever called.
pub fn call(session: &mut Session, name: &str, args: &Value) -> Result<Value, String> {
    use crate::link::{self, MeshwrightError, Sent};
    let how = |sent: Sent| if sent == Sent::ToWindow { "open_window" } else { "started" };
    match name {
        "show_in_window" => {
            let saved = session.call("save_project", &json!({})).map_err(|e| e.to_string())?;
            let path = std::path::PathBuf::from(saved["path"].as_str().unwrap_or_default());
            let path = std::path::absolute(&path).unwrap_or(path);
            let sent = link::show_in_builder(&path)?;
            Ok(json!({"path": path, "shown_in": how(sent)}))
        }
        "send_to_meshwright" => {
            let stem = session.path.as_ref().and_then(|p| p.file_stem()).map_or_else(|| "untitled".to_owned(), |s| s.to_string_lossy().into_owned());
            let dir = crate::app::data_dir().join("handoff");
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let file = dir.join(format!("{stem}.3mf"));
            let mut export = json!({"path": file});
            if let Some(ids) = args.get("ids") {
                export["ids"] = ids.clone();
            }
            let exported = session.call("export", &export).map_err(|e| e.to_string())?;
            let exe = args.get("meshwright_exe").and_then(Value::as_str).unwrap_or("");
            // Whoever calls this tool must not be able to start any program
            // they like: only a file named as Meshwright is taken.
            let named = std::path::Path::new(exe).file_name().and_then(|n| n.to_str()).is_some_and(|n| n.eq_ignore_ascii_case("Meshwright") || n.eq_ignore_ascii_case("Meshwright.exe"));
            if !exe.is_empty() && !named {
                return Err(format!("`meshwright_exe` must be the Meshwright program itself: a file named Meshwright or Meshwright.exe. The file is at {}.", file.display()));
            }
            match link::send_to_meshwright(&file, exe) {
                Ok(sent) => Ok(json!({"path": file, "parts": exported["parts"], "triangles": exported["triangles"], "sent_to": how(sent)})),
                Err(MeshwrightError::NotInstalled) => Err(format!("Meshwright was not found. The file is at {}. Pass `meshwright_exe`, or open the file in Meshwright by hand.", file.display())),
                Err(MeshwrightError::TurnedOff) => Err(format!("Meshwright is set not to accept files from other programs. The file is at {}.", file.display())),
                Err(MeshwrightError::Other(e)) => Err(format!("Meshwright did not take the file: {e}")),
            }
        }
        "work_in_window" | "selection_in_window" => Err(format!("{name} needs a connection that lasts: `mechwright --mcp`, or `--window` with `--call`.")),
        _ => session.call(name, args).map_err(|e| e.to_string()),
    }
}

const INSTRUCTIONS: &str = "Mechwright Studio designs mechanical parts for 3D printing. \
Units are millimetres, angles are degrees, Z is up, and parts rest on Z = 0. \
Every part is a closed solid. Add parts with the add_* tools, refine them with update_part, \
combine them with combine (join, cut, intersect), and test moving assemblies with add_joint, \
set_joint and check_fit. When the user speaks of the project they have open, or of what is selected, \
call work_in_window first: the tools then work in the user's window. Call check_fit before export. Export 3MF unless STL is asked for. \
Tools return the measured size and volume of what they built, so verify dimensions from the result.";

fn error(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message.into()}})
}

fn result(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

/// Answer one message. Notifications (no `id`) get no answer.
pub fn handle(desk: &mut Desk, message: &Value) -> Option<Value> {
    let id = message.get("id").cloned();
    let method = message.get("method").and_then(Value::as_str);
    let Some(method) = method else {
        // A response to something we never asked, or malformed input.
        return id.map(|id| error(id, -32600, "invalid request: no method"));
    };
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    let id = id?;
    Some(match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or("");
            let version = PROTOCOLS.iter().find(|p| **p == asked).unwrap_or(&PROTOCOLS[0]);
            desk.name = params["clientInfo"]["title"].as_str().or_else(|| params["clientInfo"]["name"].as_str()).unwrap_or_default().to_owned();
            result(
                id,
                json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {"listChanged": false}},
                    "serverInfo": {"name": SERVER_NAME, "title": "Mechwright Studio", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": INSTRUCTIONS,
                }),
            )
        }
        "ping" => result(id, json!({})),
        "tools/list" => {
            let links = link_tools();
            let list: Vec<Value> = all_tools()
                .iter()
                .map(|t| {
                    json!({
                        "name": t.name,
                        "description": t.description,
                        "inputSchema": t.input_schema,
                        "annotations": {
                            "readOnlyHint": t.read_only,
                            "destructiveHint": matches!(t.name, "new_project" | "open_project" | "delete_parts"),
                            "openWorldHint": links.iter().any(|l| l.name == t.name),
                        },
                    })
                })
                .collect();
            result(id, json!({"tools": list}))
        }
        "tools/call" => {
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return Some(error(id, -32602, "tools/call needs a tool `name`"));
            };
            if !all_tools().iter().any(|t| t.name == name) {
                return Some(error(id, -32602, format!("unknown tool: {name}")));
            }
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            // A tool that fails is a normal result marked as an error, so the
            // model reads the reason and can correct itself.
            // A panic must not take the server down with the client's work in it.
            let outcome = catch_unwind(AssertUnwindSafe(|| desk.call(name, &args)))
                .unwrap_or_else(|_| Err("Mechwright Studio hit an internal error running this tool. Nothing else was changed.".to_owned()));
            match outcome {
                Ok(mut value) => {
                    // A picture goes out as an image the model can look at,
                    // not as a wall of text.
                    let picture = value.as_object_mut().and_then(|o| o.remove("image_png_base64")).and_then(|p| p.as_str().map(str::to_owned));
                    let mut content = vec![json!({"type": "text", "text": value.to_string()})];
                    if let Some(data) = picture {
                        content.push(json!({"type": "image", "data": data, "mimeType": "image/png"}));
                    }
                    result(id, json!({"content": content, "structuredContent": value, "isError": false}))
                }
                Err(e) => result(id, json!({"content": [{"type": "text", "text": e}], "isError": true})),
            }
        }
        "resources/list" => result(id, json!({"resources": []})),
        "prompts/list" => result(id, json!({"prompts": []})),
        other => error(id, -32601, format!("method not found: {other}")),
    })
}

/// Serve until stdin closes. Nothing but protocol messages goes to stdout.
pub fn serve(session: Session) -> std::io::Result<()> {
    serve_on(Desk::new(session), std::io::stdin().lock(), std::io::stdout().lock())
}

pub fn serve_on(mut desk: Desk, mut input: impl BufRead, mut out: impl Write) -> std::io::Result<()> {
    loop {
        let mut line = Vec::new();
        if (&mut input).take(MAX_MESSAGE_BYTES + 1).read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        if line.len() as u64 > MAX_MESSAGE_BYTES && line.last() != Some(&b'\n') {
            // Skip the rest of the over-long line so the session survives it.
            loop {
                let mut rest = Vec::new();
                let n = (&mut input).take(MAX_MESSAGE_BYTES).read_until(b'\n', &mut rest)?;
                if n == 0 || rest.last() == Some(&b'\n') {
                    break;
                }
            }
            writeln!(out, "{}", error(Value::Null, -32600, "message too long (limit 4 MiB)"))?;
            out.flush()?;
            continue;
        }
        let line = String::from_utf8_lossy(&line);
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(Value::Array(batch)) => {
                let replies: Vec<Value> = batch.iter().filter_map(|m| handle(&mut desk, m)).collect();
                (!replies.is_empty()).then_some(Value::Array(replies))
            }
            Ok(message) => handle(&mut desk, &message),
            Err(e) => Some(error(Value::Null, -32700, format!("parse error: {e}"))),
        };
        if let Some(reply) = reply {
            writeln!(out, "{reply}")?;
            out.flush()?;
        }
    }
}

/// The API reference in Markdown, generated from the tool definitions so the
/// documentation cannot drift from the program.
pub fn api_markdown() -> String {
    let mut s = String::from(
        "# API reference\n\n\
<!-- Generated by `mechwright --api-docs`. Do not edit by hand: change the tool\n     definitions in crates/kernel/src/api.rs and regenerate. -->\n\n\
These are the tools of Mechwright Studio. They are available over MCP (`mechwright --mcp`) and from the command line (`mechwright --call`). \
See [MCP.md](MCP.md) for how to connect.\n\n\
Lengths are millimetres, angles are degrees, Z is up. Parts and joints are referred to by the integer `id` the tools return. \
A tool that fails explains why and leaves the project unchanged.\n\n",
    );
    s.push_str("| Tool | Changes the project | Purpose |\n|---|---|---|\n");
    for t in all_tools() {
        let first = t.description.split(". ").next().unwrap_or(t.description).trim_end_matches('.');
        s.push_str(&format!("| [`{}`](#{}) | {} | {} |\n", t.name, t.name, if t.read_only { "no" } else { "yes" }, first));
    }
    for t in all_tools() {
        s.push_str(&format!("\n## `{}`\n\n{}\n\n", t.name, t.description));
        let props = t.input_schema["properties"].as_object().cloned().unwrap_or_default();
        if props.is_empty() {
            s.push_str("No arguments.\n");
            continue;
        }
        let required: Vec<&str> = t.input_schema["required"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        s.push_str("| Argument | Type | Required | Meaning |\n|---|---|---|---|\n");
        for (name, p) in &props {
            let ty = match p["type"].as_str().unwrap_or("") {
                "array" => match p["items"]["type"].as_str() {
                    Some("number") => "[number, …]".to_owned(),
                    Some("integer") => "[integer, …]".to_owned(),
                    Some("array") if p["items"]["minItems"] == 4 => "[[x, y, width, depth], …]".to_owned(),
                    Some("array") => "[[x, y], …]".to_owned(),
                    _ => "array".to_owned(),
                },
                other => other.to_owned(),
            };
            let req = if required.contains(&name.as_str()) { "yes" } else { "" };
            s.push_str(&format!("| `{name}` | {ty} | {req} | {} |\n", p["description"].as_str().unwrap_or("")));
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use gp_kernel::text::NoFonts;

    fn session() -> Desk {
        Desk::new(Session::new(Box::new(NoFonts), Vec::new()))
    }

    #[test]
    fn a_client_can_initialize_list_and_call() {
        let mut s = session();
        let init = handle(&mut s, &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": {"name": "t", "version": "0"}}})).unwrap();
        assert_eq!(init["result"]["protocolVersion"], "2025-03-26", "the client's version is honoured when known");
        assert_eq!(init["result"]["serverInfo"]["name"], SERVER_NAME);
        assert!(handle(&mut s, &json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).is_none());

        let list = handle(&mut s, &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).unwrap();
        let names: Vec<&str> = list["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert!(names.contains(&"add_box") && names.contains(&"check_fit") && names.contains(&"export"));

        let call = handle(&mut s, &json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "add_box", "arguments": {"width": 10, "depth": 20, "height": 30}}})).unwrap();
        assert_eq!(call["result"]["isError"], false);
        assert_eq!(call["result"]["structuredContent"]["size"], json!([10.0, 20.0, 30.0]));
        // The text block carries the same JSON for clients without structured output.
        let text: Value = serde_json::from_str(call["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(text, call["result"]["structuredContent"]);
    }

    #[test]
    fn mistakes_are_reported_the_way_the_protocol_expects() {
        let mut s = session();
        let bad_tool = handle(&mut s, &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "nope"}})).unwrap();
        assert_eq!(bad_tool["error"]["code"], -32602);
        let bad_args = handle(&mut s, &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "add_box", "arguments": {"width": 1}}})).unwrap();
        assert_eq!(bad_args["result"]["isError"], true, "a failed tool is a result the model can read");
        assert!(bad_args["result"]["content"][0]["text"].as_str().unwrap().contains("depth"));
        let unknown = handle(&mut s, &json!({"jsonrpc": "2.0", "id": 3, "method": "sampling/createMessage"})).unwrap();
        assert_eq!(unknown["error"]["code"], -32601);
        let newer = handle(&mut s, &json!({"jsonrpc": "2.0", "id": 4, "method": "initialize", "params": {"protocolVersion": "2099-01-01"}})).unwrap();
        assert_eq!(newer["result"]["protocolVersion"], PROTOCOLS[0], "an unknown version gets our newest");
    }

    #[test]
    fn the_server_survives_bad_lines() {
        let long = "x".repeat(MAX_MESSAGE_BYTES as usize + 10);
        let input = format!("not json\n\n{long}\n{}\n", json!({"jsonrpc": "2.0", "id": 9, "method": "ping"}));
        let mut out = Vec::new();
        serve_on(session(), input.as_bytes(), &mut out).unwrap();
        let replies: Vec<Value> = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(replies.len(), 3);
        assert_eq!(replies[0]["error"]["code"], -32700);
        assert_eq!(replies[1]["error"]["code"], -32600);
        assert_eq!(replies[2]["id"], 9, "a ping after the bad lines is still answered");
    }

    #[test]
    fn link_tools_are_listed_and_fail_politely() {
        let mut s = session();
        let list = handle(&mut s, &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})).unwrap();
        let tool = list["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "show_in_window").expect("listed").clone();
        assert_eq!(tool["annotations"]["openWorldHint"], true);
        // Nothing saved yet: the tool says what to do and starts nothing.
        let call = handle(&mut s, &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "show_in_window", "arguments": {}}})).unwrap();
        assert_eq!(call["result"]["isError"], true);
        assert!(call["result"]["content"][0]["text"].as_str().unwrap().contains("path"));
    }

    /// `docs/API.md` must be what the program generates.
    #[test]
    fn the_api_reference_is_up_to_date() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/API.md");
        let on_disk = std::fs::read_to_string(&path).unwrap_or_default().replace("\r\n", "\n");
        assert!(on_disk == api_markdown(), "docs/API.md is stale: run `cargo run -p mechwright -- --api-docs > docs/API.md`");
    }
}
