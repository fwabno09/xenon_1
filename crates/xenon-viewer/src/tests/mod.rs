//! The viewer's tests: the server over real sockets, and -- where a
//! feature is the page and the server together -- the page's side of it
//! (`UI_HTML`, the GUI crate's page).
//!
//! This file holds what the tests share: the locks that keep tests which
//! touch the process-wide session apart, a real server on an ephemeral
//! port, and small HTTP and JSON helpers. Tests that read only the page
//! live with the page, in `crates/xenon-ui/tests/`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod browsing;
mod editing;
mod features_shapes;
mod features_text;
mod gui_contract;
mod launching;
mod opening;
mod pictures;
mod recents;
mod saving;
mod verifying;
mod version_history;

use crate::files::*;
use crate::recent;
use crate::render::*;
use crate::server::*;
use crate::session::*;
use std::io::Read;
use std::io::Write;
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::time::Duration;
use xenon_core::engine::{Blob, Engine};

/// Serialises every test that touches the process-wide [`SESSION`] /
/// [`RENDER_CACHE`] globals. Without it these are genuinely racy: each
/// opens a deck then reads back global state, so a sibling opening a
/// different deck in between makes the read someone else's session.
/// They happened to pass under cargo's default thread pool, which is
/// exactly the luck that becomes an intermittent CI failure later.
static GLOBAL_STATE: Mutex<()> = Mutex::new(());

fn lock_globals() -> std::sync::MutexGuard<'static, ()> {
    GLOBAL_STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// [`SESSION`] and [`VERIFY`] are process-wide, and `cargo test` runs
/// this module's tests in parallel threads of one process. Without this,
/// one test's `open_deck` replaces the deck another test is mid-way
/// through verifying. Every test that touches either static takes this
/// first.
static TEST_LOCK: Mutex<()> = Mutex::new(());

fn exclusive() -> MutexGuard<'static, ()> {
    // A panicking test poisons the lock; the next test should still run
    // and report its own failure rather than inheriting that one.
    TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The text of one function of the page's script, by its opening line
/// (`"function showSlide(n) {"`): what the tests that pin how a feature is
/// built read.
fn body(start: &str) -> &'static str {
    xenon_ui::function_body(start).unwrap_or_else(|| panic!("{start} is in the page"))
}

fn corpus(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
        .join("00_smoke")
        .join(name)
}

/// Bind port 0 on loopback and run the *real* [`serve_on`] loop over it,
/// so the endpoint tests below exercise routing, threading, and the HTTP
/// framing rather than calling handlers directly. The thread is never
/// joined -- the loop only ends with the process.
fn start_test_server() -> u16 {
    let listener = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0))
        .expect("bind an ephemeral loopback port");
    let port = listener.local_addr().expect("local_addr").port();
    std::thread::spawn(move || {
        let _ = serve_on(&listener);
    });
    port
}

/// One request, one response, read to EOF (every response this crate
/// writes sets `Connection: close`). Returns the status code and the
/// raw body bytes -- *bytes*, because the whole point of the byte
/// equality test below is that nothing re-encodes the report.
fn http_call(port: u16, method: &str, target: &str) -> (u16, Vec<u8>) {
    let mut stream = TcpStream::connect(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port))
        .expect("connect to the test server");
    let request =
        format!("{method} {target} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).expect("write request");
    stream.flush().expect("flush request");

    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).expect("read response");
    let sep = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("a response with a header terminator");
    let head = String::from_utf8_lossy(&raw[..sep]).into_owned();
    let status: u16 = head
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .expect("a status code on the response line");
    (status, raw[sep + 4..].to_vec())
}

/// Poll `/api/verify/status` the way the page does until the job leaves
/// `"running"`, and return the final status body.
fn poll_until_terminal(port: u16) -> String {
    for _ in 0..4000 {
        let (code, body) = http_call(port, "GET", "/api/verify/status");
        assert_eq!(code, 200, "status endpoint must always answer");
        let status = String::from_utf8_lossy(&body).into_owned();
        if !status.contains(r#""state":"running""#) {
            return status;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the verify job never left the running state");
}

fn job_id_of(body: &[u8]) -> u64 {
    let text = String::from_utf8_lossy(body).into_owned();
    let tail = text
        .split(r#""job":"#)
        .nth(1)
        .expect("a job id in the body");
    tail.chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .expect("the job id parses")
}

/// Opening a real corpus deck through this crate's own entry point
/// reports the engine's own slide count -- proving the viewer is
/// reading a real package, not a stub.
/// [`http_call`] with a request body, for the `POST` endpoints.
fn http_post(port: u16, target: &str, body: &str) -> (u16, Vec<u8>) {
    let mut stream = TcpStream::connect(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port))
        .expect("connect to the test server");
    let request = format!(
        "POST {target} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\
             Content-Length: {}\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).expect("write request");
    stream.flush().expect("flush request");

    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).expect("read response");
    let sep = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("a response with a header terminator");
    let head = String::from_utf8_lossy(&raw[..sep]).into_owned();
    let status: u16 = head
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .expect("a status code on the response line");
    (status, raw[sep + 4..].to_vec())
}

/// The first `"object_id"` in a `"kind":"slide"` model view -- enough to
/// aim a real transaction at a real shape without hardcoding a hash that
/// a fixture change would silently invalidate.
fn first_shape_id(body: &str) -> String {
    let shapes = body
        .split_once(r#""shapes":["#)
        .map(|(_, rest)| rest)
        .expect("a slide model view names a shapes array");
    let at = shapes
        .find(r#""object_id":""#)
        .expect("at least one shape on the fixture's first slide");
    let rest = &shapes[at + r#""object_id":""#.len()..];
    let end = rest.find('"').expect("a terminated object_id");
    rest[..end].to_string()
}

/// [`http_call`], but returning the response *head* -- the only place a
/// `Content-Disposition` can be checked.
fn http_call_head(port: u16, target: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port))
        .expect("connect to the test server");
    let request = format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).expect("write request");
    stream.flush().expect("flush request");
    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).expect("read response");
    let sep = buf
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("a response with a header terminator");
    let head = String::from_utf8_lossy(&buf[..sep]).into_owned();
    let status: u16 = head
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .expect("a status code");
    (status, head)
}

/// Percent-encode a query value the way the page's `encodeURIComponent`
/// does, for the tests above. Deliberately conservative -- it encodes
/// everything that is not unreserved, which is always valid even where
/// it is not required.
fn percent_encode_for_test(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() * 3);
    for byte in raw.as_bytes() {
        let c = *byte as char;
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~') {
            out.push(c);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// A private recent-list folder for one test, installed for the whole
/// test process and removed again on drop. Every test that uses it
/// holds [`exclusive`] first, so two never share a folder.
struct RecentDir(PathBuf);

impl RecentDir {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("xenon-viewer-recent-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a scratch data folder");
        recent::set_dir(Some(dir.clone()));
        RecentDir(dir)
    }
}

impl Drop for RecentDir {
    fn drop(&mut self) {
        recent::set_dir(None);
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn json_field<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let at = json.find(&format!("\"{key}\":\""))? + key.len() + 4;
    json[at..].split('"').next()
}

/// Every op name the engine admits, asked of the engine itself.
///
/// There is no public accessor for the op set, but a refused
/// transaction names it: `E_INVALID_ARG`'s record carries
/// `"supported_ops":[...]`. Provoking one is a smaller price than
/// keeping a second copy of the list in this file.
/// Every preset outline the renderer draws, asked of the engine the
/// same way: its refusal of a preset it lacks lists the ones it has.
fn engine_supported_geometries() -> Vec<String> {
    let blobs = [Blob {
        name: "document",
        bytes: BLANK_DECK,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("the blank template opens");
    let err = engine
        .apply_transaction(
            r#"{"ops":[{"set_shape_geometry":{"target":"00000000000000000000000000000000","preset":"xenon_no_such_outline"}}]}"#,
        )
        .expect_err("an unknown preset must be refused");
    let record = err.record().to_string();
    let key = r#""supported_geometries":["#;
    let from = record.find(key).expect("the refusal names the presets") + key.len();
    let len = record[from..].find(']').expect("a closed array");
    record[from..from + len]
        .split(',')
        .map(|name| name.trim().trim_matches('"').to_string())
        .filter(|name| !name.is_empty())
        .collect()
}

fn engine_supported_ops() -> Vec<String> {
    let blobs = [Blob {
        name: "document",
        bytes: BLANK_DECK,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("the blank template opens");
    let err = engine
        .apply_transaction(r#"{"ops":[{"xenon_no_such_op":{}}]}"#)
        .expect_err("an unknown op must be refused");
    let record = err.record().to_string();

    let key = r#""supported_ops":["#;
    let from = record.find(key).expect("the refusal names the op set") + key.len();
    let len = record[from..].find(']').expect("a closed array");
    record[from..from + len]
        .split(',')
        .map(|name| name.trim().trim_matches('"').to_string())
        .filter(|name| !name.is_empty())
        .collect()
}
