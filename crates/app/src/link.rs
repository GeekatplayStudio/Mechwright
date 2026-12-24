//! Geekatplay Link: how this app finds and talks to its siblings.
//! This is the reference implementation of the Geekatplay Link protocol.
//!
//! * the **app card**: a JSON file other apps read to find this one;
//! * the **inbox**: a loopback HTTP listener through which another program can
//!   ask the open window to open a file;
//! * the **client** side: handing a file to an open Mechwright window or to
//!   Meshwright.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

pub const APP_ID: &str = "mechwright";
pub const TOKEN_HEADER: &str = "X-Geekatplay-Token";
const MAX_BODY: usize = 16 * 1024;
const MAX_HEAD: usize = 8 * 1024;
const OPENS_PER_MINUTE: usize = 20;
const TIMEOUT: Duration = Duration::from_secs(3);

// ---- shared folders ----------------------------------------------------

/// Machine-local data of the user: `%LOCALAPPDATA%` and its equivalents.
fn local_data() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    }
}

/// Where every Geekatplay app leaves its card.
pub fn apps_dir() -> PathBuf {
    if let Some(home) = std::env::var_os("MECHWRIGHT_HOME") {
        return PathBuf::from(home).join("apps");
    }
    local_data().unwrap_or_else(std::env::temp_dir).join("Geekatplay").join("apps")
}

fn card_path(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.json"))
}

/// This app's card. `inbox` is present only while a window is listening.
pub fn card(inbox: Option<(u16, &str)>) -> Value {
    let mut card = json!({
        "link": 1,
        "id": APP_ID,
        "name": "Mechwright Studio",
        "version": env!("CARGO_PKG_VERSION"),
        "exe": std::env::current_exe().unwrap_or_default(),
        "mcp": ["--mcp"],
        "opens": ["gpb"],
        "accepts": [],
        "exports": ["3mf", "stl"],
    });
    if let Some((port, token)) = inbox {
        card["inbox"] = json!({"port": port, "token": token, "pid": std::process::id()});
    }
    card
}

pub fn write_card(dir: &Path, inbox: Option<(u16, &str)>) {
    let _ = std::fs::create_dir_all(dir);
    if let Ok(text) = serde_json::to_string_pretty(&card(inbox)) {
        let _ = gp_kernel::export::write_atomic(&card_path(dir, APP_ID), text.as_bytes());
    }
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

/// 256 random bits from the operating system, as hex.
fn random_token() -> Option<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).ok()?;
    Some(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Comparison whose time does not depend on where the strings differ.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |acc, (x, y)| acc | (x ^ y)) == 0
}

// ---- inbox: the serving side -------------------------------------------

pub struct Request {
    pub method: String,
    pub path: String,
    /// Names in lower case.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }
}

fn refuse(status: u16, message: &str) -> (u16, Value) {
    (status, json!({"ok": false, "error": message}))
}

/// Read one HTTP request. Errors are the answer to send back.
fn read_request(stream: &mut impl Read) -> Result<Request, (u16, Value)> {
    let mut data = Vec::new();
    let mut chunk = [0u8; 2048];
    let head_end = loop {
        if let Some(i) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        if data.len() > MAX_HEAD {
            return Err(refuse(413, "The request is too long."));
        }
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return Err(refuse(400, "The request was cut short.")),
            Ok(n) => data.extend_from_slice(&chunk[..n]),
        }
    };
    let head = String::from_utf8_lossy(&data[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let method = first.next().unwrap_or("").to_owned();
    let path = first.next().unwrap_or("").to_owned();
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(n, v)| (n.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .collect();
    let mut body = data[head_end + 4..].to_vec();
    let mut request = Request { method, path, headers, body: Vec::new() };
    if request.method == "POST" {
        let length: usize = request
            .header("content-length")
            .and_then(|v| v.parse().ok())
            .ok_or_else(|| refuse(411, "Send a Content-Length."))?;
        if length > MAX_BODY {
            return Err(refuse(413, "The request is too long."));
        }
        while body.len() < length {
            match stream.read(&mut chunk) {
                Ok(0) | Err(_) => return Err(refuse(400, "The request was cut short.")),
                Ok(n) => body.extend_from_slice(&chunk[..n]),
            }
        }
        body.truncate(length);
        request.body = body;
    }
    Ok(request)
}

/// Decide the answer to a request. Returns the file to open, if any.
/// `recent` holds the times of recent opens, for the rate limit.
pub fn answer(request: &Request, port: u16, token: &str, recent: &mut Vec<Instant>) -> (u16, Value, Option<PathBuf>) {
    let no = |status, message: &str| {
        let (s, v) = refuse(status, message);
        (s, v, None)
    };
    // A browser always sends one of these; no web page may reach the inbox.
    if request.header("origin").is_some() || request.header("sec-fetch-site").is_some() {
        return no(403, "Web pages cannot send files to Mechwright Studio.");
    }
    // Guards against DNS rebinding.
    if request.header("host") != Some(format!("127.0.0.1:{port}").as_str()) {
        return no(403, "Wrong address.");
    }
    if !matches!(request.method.as_str(), "GET" | "POST") {
        return no(403, "Only GET and POST are accepted.");
    }
    if !request.header(&TOKEN_HEADER.to_ascii_lowercase()).is_some_and(|t| same(t, token)) {
        return no(403, "Wrong or missing token. Read it again from the app card.");
    }
    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/ping") => (200, json!({"ok": true, "app": APP_ID, "version": env!("CARGO_PKG_VERSION")}), None),
        ("POST", "/open") => {
            if !request.header("content-type").is_some_and(|c| c.to_ascii_lowercase().starts_with("application/json")) {
                return no(415, "Send JSON.");
            }
            let Ok(body) = serde_json::from_slice::<Value>(&request.body) else {
                return no(400, "The body is not valid JSON.");
            };
            let Some(text) = body.get("path").and_then(Value::as_str) else {
                return no(400, "Give the file as `path`.");
            };
            let path = PathBuf::from(text);
            if text.starts_with("\\\\") || text.starts_with("//") || !path.is_absolute() {
                return no(400, "`path` must be an absolute path on a local drive.");
            }
            if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case(crate::app::FILE_EXT)) {
                return no(400, "Mechwright Studio opens .gpb project files only.");
            }
            if !path.is_file() {
                return no(400, "There is no file at `path`.");
            }
            let now = Instant::now();
            recent.retain(|t| now.duration_since(*t) < Duration::from_secs(60));
            if recent.len() >= OPENS_PER_MINUTE {
                return no(429, "Too many requests. Wait a minute.");
            }
            recent.push(now);
            (200, json!({"ok": true, "path": path, "message": "Opening in Mechwright Studio."}), Some(path))
        }
        _ => no(404, "Nothing here."),
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        411 => "Length Required",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        429 => "Too Many Requests",
        _ => "Error",
    }
}

fn respond(stream: &mut impl Write, status: u16, body: &Value) {
    let body = body.to_string();
    let _ = write!(
        stream,
        "HTTP/1.0 {status} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        reason(status),
        body.len()
    );
    let _ = stream.flush();
}

/// The listening side, alive as long as the window that owns it.
pub struct Inbox {
    pub port: u16,
    files: Receiver<PathBuf>,
    dir: PathBuf,
}

impl Inbox {
    /// Start listening and publish the card. `wake` is called when a file
    /// arrives, so an idle window notices.
    pub fn start(wake: impl Fn() + Send + 'static) -> Option<Self> {
        Self::start_in(apps_dir(), wake)
    }

    fn start_in(dir: PathBuf, wake: impl Fn() + Send + 'static) -> Option<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).ok()?;
        let port = listener.local_addr().ok()?.port();
        let token = random_token()?;
        write_card(&dir, Some((port, &token)));
        let (tx, files): (Sender<PathBuf>, _) = channel();
        std::thread::Builder::new()
            .name("link-inbox".into())
            .spawn(move || {
                let mut recent = Vec::new();
                for stream in listener.incoming() {
                    let Ok(mut stream) = stream else { continue };
                    let _ = stream.set_read_timeout(Some(TIMEOUT));
                    let _ = stream.set_write_timeout(Some(TIMEOUT));
                    match read_request(&mut stream) {
                        Ok(request) => {
                            let (status, body, file) = answer(&request, port, &token, &mut recent);
                            respond(&mut stream, status, &body);
                            if let Some(file) = file {
                                if tx.send(file).is_err() {
                                    return; // the window is gone
                                }
                                wake();
                            }
                        }
                        Err((status, body)) => respond(&mut stream, status, &body),
                    }
                }
            })
            .ok()?;
        Some(Self { port, files, dir })
    }

    /// A file another program asked us to open, if one is waiting.
    pub fn poll(&self) -> Option<PathBuf> {
        self.files.try_recv().ok()
    }
}

impl Drop for Inbox {
    fn drop(&mut self) {
        // Keep the card (it says where the app is installed) but stop
        // advertising an inbox, unless a newer window has taken over.
        let ours = read_json(&card_path(&self.dir, APP_ID)).is_some_and(|c| c["inbox"]["port"] == self.port);
        if ours {
            write_card(&self.dir, None);
        }
    }
}

// ---- client side -------------------------------------------------------

/// One request to a loopback inbox. Returns the JSON body of a 200 answer,
/// or the sentence the other side gave for refusing.
fn request(port: u16, method: &str, path: &str, token_header: &str, token: &str, body: Option<&Value>) -> Result<Value, String> {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&addr, TIMEOUT).map_err(|e| e.to_string())?;
    let _ = stream.set_read_timeout(Some(TIMEOUT));
    let _ = stream.set_write_timeout(Some(TIMEOUT));
    let body = body.map(Value::to_string).unwrap_or_default();
    let mut head = format!("{method} {path} HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\n{token_header}: {token}\r\n");
    if method == "POST" {
        head.push_str(&format!("Content-Type: application/json\r\nContent-Length: {}\r\n", body.len()));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(body.as_bytes())).map_err(|e| e.to_string())?;
    let mut reply = Vec::new();
    let _ = stream.take(64 * 1024).read_to_end(&mut reply);
    let text = String::from_utf8_lossy(&reply);
    let (head, body) = text.split_once("\r\n\r\n").ok_or("no answer")?;
    let ok = head.split(' ').nth(1) == Some("200");
    let json: Value = serde_json::from_str(body).map_err(|_| "the answer was not JSON".to_owned())?;
    if ok && json["ok"] == true {
        Ok(json)
    } else {
        Err(json["error"].as_str().unwrap_or("the request was refused").to_owned())
    }
}

/// How a file reached the other app.
#[derive(Debug, PartialEq)]
pub enum Sent {
    /// An open window took it.
    ToWindow,
    /// No window was listening, so the app was started with the file.
    Started,
}

fn start(exe: &Path, file: &Path) -> Result<Sent, String> {
    std::process::Command::new(exe).arg(file).spawn().map(|_| Sent::Started).map_err(|e| format!("{}: {e}", exe.display()))
}

/// Show a project in a Mechwright window: the open one if it listens, else a new one.
pub fn show_in_builder(file: &Path) -> Result<Sent, String> {
    show_in_builder_from(&apps_dir(), file)
}

fn show_in_builder_from(dir: &Path, file: &Path) -> Result<Sent, String> {
    let card = read_json(&card_path(dir, APP_ID)).unwrap_or(Value::Null);
    let inbox = &card["inbox"];
    if let (Some(port), Some(token)) = (inbox["port"].as_u64().and_then(|p| u16::try_from(p).ok()), inbox["token"].as_str()) {
        match request(port, "POST", "/open", TOKEN_HEADER, token, Some(&json!({"path": file, "source": APP_ID}))) {
            Ok(_) => return Ok(Sent::ToWindow),
            // A refusal from a live window is the answer; a dead port is not.
            Err(e) if request(port, "GET", "/ping", TOKEN_HEADER, token, None).is_ok() => return Err(e),
            Err(_) => {}
        }
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    start(&exe, file)
}

/// Where Meshwright might be installed, most specific first.
fn meshwright_candidates(dir: &Path, configured: &str) -> Vec<PathBuf> {
    let mut list = Vec::new();
    if !configured.is_empty() {
        list.push(PathBuf::from(configured));
    }
    // A card, once Meshwright writes one.
    if let Some(exe) = read_json(&card_path(dir, "meshwright")).and_then(|c| c["exe"].as_str().map(PathBuf::from)) {
        list.push(exe);
    }
    let name = if cfg!(windows) { "Meshwright.exe" } else { "Meshwright" };
    if let Some(local) = local_data() {
        list.push(local.join("Programs").join("Meshwright").join(name));
    }
    for var in ["PROGRAMFILES", "PROGRAMFILES(X86)"] {
        if let Some(base) = std::env::var_os(var) {
            list.push(PathBuf::from(base).join("Meshwright").join(name));
        }
    }
    list
}

pub fn find_meshwright(configured: &str) -> Option<PathBuf> {
    meshwright_candidates(&apps_dir(), configured).into_iter().find(|p| p.is_file())
}

/// Why a file could not be handed to Meshwright.
#[derive(Debug, PartialEq)]
pub enum MeshwrightError {
    /// Not running and not found on disk: ask the user where it is.
    NotInstalled,
    /// The user switched off receiving files in Meshwright.
    TurnedOff,
    Other(String),
}

/// Hand a mesh file to Meshwright: its open window if it has one (through its
/// own inbox, `%LOCALAPPDATA%\Meshwright\inbox.json`), else start it.
pub fn send_to_meshwright(file: &Path, configured_exe: &str) -> Result<Sent, MeshwrightError> {
    let inbox = local_data().map(|d| d.join("Meshwright").join("inbox.json")).and_then(|p| read_json(&p)).unwrap_or(Value::Null);
    let port = inbox["port"].as_u64().and_then(|p| u16::try_from(p).ok());
    if let (Some(port), Some(token)) = (port, inbox["token"].as_str()) {
        let header = "X-Meshwright-Token";
        match request(port, "POST", "/open", header, token, Some(&json!({"path": file, "source": APP_ID}))) {
            Ok(_) => return Ok(Sent::ToWindow),
            Err(e) if request(port, "GET", "/ping", header, token, None).is_ok() => return Err(MeshwrightError::Other(e)),
            Err(_) => {} // stale file: fall through and start it
        }
    } else if inbox["off"] == true && request_alive(&inbox) {
        return Err(MeshwrightError::TurnedOff);
    }
    let exe = find_meshwright(configured_exe).ok_or(MeshwrightError::NotInstalled)?;
    start(&exe, file).map_err(MeshwrightError::Other)
}

/// Whether the process that wrote an inbox file still runs. Without a portable
/// way to ask, assume it does on Windows only when the tasklist says so.
fn request_alive(inbox: &Value) -> bool {
    let Some(pid) = inbox["pid"].as_u64() else { return false };
    if cfg!(windows) {
        std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
            .output()
            .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains(&format!("\"{pid}\"")))
    } else {
        Path::new(&format!("/proc/{pid}")).exists()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(method: &str, path: &str, port: u16, extra: &[(&str, &str)], body: &str) -> Request {
        let mut headers = vec![("host".to_owned(), format!("127.0.0.1:{port}"))];
        headers.extend(extra.iter().map(|(n, v)| ((*n).to_owned(), (*v).to_owned())));
        Request { method: method.into(), path: path.into(), headers, body: body.as_bytes().to_vec() }
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("gp-link-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_inbox_refuses_everyone_it_should() {
        let token = "secret";
        let auth = ("x-geekatplay-token", token);
        let json = ("content-type", "application/json");
        let mut recent = Vec::new();
        let mut status = |r: Request| answer(&r, 7000, token, &mut recent).0;

        assert_eq!(status(req("GET", "/ping", 7000, &[auth], "")), 200);
        assert_eq!(status(req("GET", "/ping", 7000, &[], "")), 403, "no token");
        assert_eq!(status(req("GET", "/ping", 7000, &[("x-geekatplay-token", "secreT")], "")), 403, "wrong token");
        assert_eq!(status(req("GET", "/ping", 7000, &[auth, ("origin", "https://example.com")], "")), 403, "a web page");
        assert_eq!(status(req("GET", "/ping", 7000, &[auth, ("sec-fetch-site", "cross-site")], "")), 403, "a browser");
        assert_eq!(status(req("GET", "/ping", 7001, &[auth], "")), 403, "wrong Host");
        assert_eq!(status(req("DELETE", "/open", 7000, &[auth], "")), 403);
        assert_eq!(status(req("GET", "/elsewhere", 7000, &[auth], "")), 404);
        assert_eq!(status(req("POST", "/open", 7000, &[auth], "{}")), 415, "not declared as JSON");
        assert_eq!(status(req("POST", "/open", 7000, &[auth, json], "nonsense")), 400);
        assert_eq!(status(req("POST", "/open", 7000, &[auth, json], "{}")), 400, "no path");
        assert_eq!(status(req("POST", "/open", 7000, &[auth, json], r#"{"path":"relative.gpb"}"#)), 400);
        assert_eq!(status(req("POST", "/open", 7000, &[auth, json], r#"{"path":"\\\\server\\share\\a.gpb"}"#)), 400, "network path");
    }

    #[test]
    fn only_existing_project_files_are_accepted_and_not_too_often() {
        let dir = temp("accept");
        let good = dir.join("part.gpb");
        std::fs::write(&good, "{}").unwrap();
        let other = dir.join("part.exe");
        std::fs::write(&other, "").unwrap();
        let headers = [("x-geekatplay-token", "t"), ("content-type", "application/json; charset=utf-8")];
        let open = |p: &Path, recent: &mut Vec<Instant>| answer(&req("POST", "/open", 9, &headers, &json!({"path": p}).to_string()), 9, "t", recent);

        let mut recent = Vec::new();
        let (status, body, file) = open(&good, &mut recent);
        assert_eq!((status, file.as_deref()), (200, Some(good.as_path())));
        assert_eq!(body["ok"], true);
        assert_eq!(open(&other, &mut recent).0, 400, "not a project file");
        assert_eq!(open(&dir.join("missing.gpb"), &mut recent).0, 400);
        for _ in 1..OPENS_PER_MINUTE {
            assert_eq!(open(&good, &mut recent).0, 200);
        }
        assert_eq!(open(&good, &mut recent).0, 429, "rate limit");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The real thing over a real socket: card, listener, client.
    #[test]
    fn a_file_travels_from_client_to_window() {
        let dir = temp("roundtrip");
        let file = dir.join("box.gpb");
        std::fs::write(&file, "{}").unwrap();
        let inbox = Inbox::start_in(dir.clone(), || {}).expect("can listen on loopback");

        let card = read_json(&card_path(&dir, APP_ID)).unwrap();
        assert_eq!(card["id"], APP_ID);
        assert_eq!(card["inbox"]["port"], inbox.port);
        let token = card["inbox"]["token"].as_str().unwrap().to_owned();
        assert_eq!(token.len(), 64);

        assert_eq!(show_in_builder_from(&dir, &file), Ok(Sent::ToWindow));
        assert_eq!(inbox.poll().as_deref(), Some(file.as_path()));
        assert_eq!(inbox.poll(), None);

        // A live window's refusal is reported, not worked around by starting a copy.
        let wrong = dir.join("notes.txt");
        std::fs::write(&wrong, "").unwrap();
        assert!(show_in_builder_from(&dir, &wrong).unwrap_err().contains(".gpb"));
        assert!(request(inbox.port, "GET", "/ping", TOKEN_HEADER, "bad", None).unwrap_err().contains("token"));

        drop(inbox);
        let card = read_json(&card_path(&dir, APP_ID)).unwrap();
        assert!(card.get("inbox").is_none(), "a closed window no longer advertises an inbox");
        assert_eq!(card["mcp"], json!(["--mcp"]), "but the card still says how to start the app");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_configured_meshwright_path_comes_first() {
        let dir = temp("mw");
        let list = meshwright_candidates(&dir, "D:/Tools/Meshwright.exe");
        assert_eq!(list[0], PathBuf::from("D:/Tools/Meshwright.exe"));
        std::fs::write(card_path(&dir, "meshwright"), r#"{"exe":"C:/x/Meshwright.exe"}"#).unwrap();
        assert_eq!(meshwright_candidates(&dir, "")[0], PathBuf::from("C:/x/Meshwright.exe"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
