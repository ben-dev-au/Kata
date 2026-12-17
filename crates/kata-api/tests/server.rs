// SPDX-License-Identifier: AGPL-3.0-or-later
//! The local server on a real socket: off until turned on, answering only
//! this machine's own addresses, a key or a listed address, and requests
//! within their limits. Each test serves on a free port with a library of
//! its own.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use kata_api::config::Config;
use kata_api::lock::{LOCK_FILE, kata_is_open};
use kata_api::server::{AnkiDoor, Limits, ServeError, ServerHandle, State, Switch, serve};
use kata_api::{Backend, Direct, Request, Response};
use kata_core::clock::ManualClock;
use kata_core::store::Library;

const KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// Answers the AnkiConnect door with whether the address was listed, so a
/// test sees what reached it.
struct Echo;

impl AnkiDoor for Echo {
    fn answer(&self, body: &[u8], _: Option<&str>, listed: bool, key: &str, _: &dyn Backend) -> Vec<u8> {
        format!(r#"{{"listed":{listed},"keyKnown":{},"body":{}}}"#, key == KEY, body.len()).into_bytes()
    }
}

struct Served {
    server: Option<ServerHandle>,
    backend: Arc<Direct>,
    port: u16,
}

impl Drop for Served {
    fn drop(&mut self) {
        if let Some(server) = self.server.take() {
            server.stop();
        }
    }
}

fn config(allowed: &[&str]) -> Config {
    Config { on: true, port: 0, key: KEY.into(), allowed: allowed.iter().map(|&a| a.to_owned()).collect() }
}

fn served_with(allowed: &[&str], limits: Limits) -> Served {
    let library = Library::open_in_memory(Box::new(ManualClock::new(1_764_800_000_000))).unwrap();
    let backend = Arc::new(Direct::new(library));
    let server = serve(
        Arc::new(RwLock::new(config(allowed))),
        Arc::clone(&backend) as Arc<dyn Backend>,
        Some(Arc::new(Echo)),
        limits,
    )
    .unwrap();
    let port = server.port();
    Served { server: Some(server), backend, port }
}

fn served(allowed: &[&str]) -> Served {
    served_with(allowed, Limits::DEFAULT)
}

/// The decks the library holds now.
fn decks(served: &Served) -> usize {
    match served.backend.call(&kata_api::Caller::Cli, Request::Decks).unwrap() {
        Response::Decks(lines) => lines.len(),
        other => panic!("{other:?}"),
    }
}

/// What came back: the status, the head's lines, the body.
struct Answer {
    status: u16,
    head: String,
    body: String,
}

fn send(port: u16, raw: &[u8]) -> Answer {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    stream.write_all(raw).unwrap();
    let mut got = Vec::new();
    stream.read_to_end(&mut got).unwrap();
    let text = String::from_utf8(got).unwrap();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status = head.split(' ').nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
    Answer { status, head: head.to_owned(), body: body.to_owned() }
}

/// A POST to `path` with `headers` (each `Name: value`) and `body`.
fn post(port: u16, path: &str, headers: &[&str], body: &str) -> Answer {
    let mut raw = format!("POST {path} HTTP/1.1\r\nContent-Length: {}\r\n", body.len());
    for header in headers {
        raw.push_str(header);
        raw.push_str("\r\n");
    }
    raw.push_str("\r\n");
    raw.push_str(body);
    send(port, raw.as_bytes())
}

fn host(port: u16) -> String {
    format!("Host: 127.0.0.1:{port}")
}

fn bearer() -> String {
    format!("Authorization: Bearer {KEY}")
}

#[test]
fn a_request_with_the_key_is_answered() {
    let s = served(&[]);
    let answer = post(s.port, "/v1/createDeck", &[&host(s.port), &bearer()], r#"{"path": "Biology"}"#);
    assert_eq!(answer.status, 200, "{}", answer.body);
    assert_eq!(decks(&s), 1);
    let answer = post(s.port, "/v1/decks", &[&format!("Host: localhost:{}", s.port), &bearer()], "");
    assert_eq!(answer.status, 200, "{}", answer.body);
    assert!(answer.body.contains(r#""path":"Biology""#), "{}", answer.body);
}

#[test]
fn a_refused_request_says_why_as_json() {
    let s = served(&[]);
    let answer = post(s.port, "/v1/card", &[&host(s.port), &bearer()], r#"{"id": "3f2a"}"#);
    assert_eq!(answer.status, 400);
    let error: serde_json::Value = serde_json::from_str(&answer.body).unwrap();
    assert_eq!(error["error"]["kind"], "badInput");
    assert_eq!(error["error"]["message"], "`3f2a` isn't a card id. `kata find` lists ids.");
    let answer = post(s.port, "/v1/dropLibrary", &[&host(s.port), &bearer()], "");
    assert_eq!(answer.status, 400, "{}", answer.body);
}

#[test]
fn off_means_nothing_listens() {
    let port = {
        let free = TcpListener::bind("127.0.0.1:0").unwrap();
        free.local_addr().unwrap().port()
    };
    let library = Library::open_in_memory(Box::new(ManualClock::new(0))).unwrap();
    let config = Arc::new(RwLock::new(Config { on: false, port, ..config(&[]) }));
    let switch = Switch::new(Arc::clone(&config), Arc::new(Direct::new(library)), None, Limits::DEFAULT);
    assert_eq!(switch.apply(), State::Off);
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err(), "nothing listens");
    config.write().unwrap().on = true;
    assert_eq!(switch.apply(), State::Listening(port));
    assert!(TcpStream::connect(("127.0.0.1", port)).is_ok());
    config.write().unwrap().on = false;
    assert_eq!(switch.apply(), State::Off);
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err(), "turned off again");
}

// Review focus 1: a website reaching the API.

#[test]
fn a_page_posting_without_preflight_changes_nothing() {
    let s = served(&[]);
    let page = ["Origin: https://example.com", "Content-Type: text/plain"];
    for path in ["/v1/createDeck", "/"] {
        let answer =
            post(s.port, path, &[&host(s.port), &bearer(), page[0], page[1]], r#"{"path": "Biology"}"#);
        assert_eq!((answer.status, answer.body.as_str()), (403, ""), "{path}");
        assert!(!answer.head.contains("Access-Control-Allow-Origin"));
    }
    assert_eq!(decks(&s), 0);
}

#[test]
fn a_rebound_hostname_is_refused() {
    let s = served(&[]);
    let answer = post(
        s.port,
        "/v1/createDeck",
        &[&format!("Host: evil.example:{}", s.port), &bearer()],
        r#"{"path": "Biology"}"#,
    );
    assert_eq!(answer.status, 403);
    let answer = post(s.port, "/v1/createDeck", &[&bearer()], r#"{"path": "Biology"}"#);
    assert_eq!(answer.status, 403, "no host at all");
    assert_eq!(decks(&s), 0);
}

#[test]
fn no_key_is_401_and_changes_nothing() {
    let s = served(&[]);
    let answer = post(s.port, "/v1/createDeck", &[&host(s.port)], r#"{"path": "Biology"}"#);
    assert_eq!(answer.status, 401);
    let wrong = format!("Authorization: Bearer {}", "f".repeat(64));
    let answer = post(s.port, "/v1/createDeck", &[&host(s.port), &wrong], r#"{"path": "Biology"}"#);
    assert_eq!(answer.status, 401);
    assert_eq!(decks(&s), 0);
}

#[test]
fn a_key_in_the_address_is_refused() {
    let s = served(&[]);
    let answer = post(
        s.port,
        &format!("/v1/createDeck?key={KEY}"),
        &[&host(s.port), &bearer()],
        r#"{"path": "Biology"}"#,
    );
    assert_eq!(answer.status, 400);
    assert!(!answer.body.contains(KEY));
    assert_eq!(decks(&s), 0);
}

#[test]
fn a_null_origin_is_refused() {
    let s = served(&[]);
    for path in ["/v1/createDeck", "/"] {
        let answer =
            post(s.port, path, &[&host(s.port), &bearer(), "Origin: null"], r#"{"path": "Biology"}"#);
        assert_eq!(answer.status, 403, "{path}");
    }
    assert_eq!(decks(&s), 0);
}

#[test]
fn a_listed_address_needs_no_key() {
    let s = served(&["app://obsidian.md"]);
    let answer = post(s.port, "/", &[&host(s.port), "Origin: app://obsidian.md"], r#"{"action":"version"}"#);
    assert_eq!(answer.status, 200);
    assert!(answer.body.starts_with(r#"{"listed":true"#), "{}", answer.body);
    assert!(answer.head.contains("Access-Control-Allow-Origin: app://obsidian.md"), "{}", answer.head);
    // Kata's own operations always need the key.
    let answer = post(s.port, "/v1/decks", &[&host(s.port), "Origin: app://obsidian.md"], "");
    assert_eq!(answer.status, 401);
}

#[test]
fn an_extension_needs_the_key_but_no_listing() {
    let s = served(&[]);
    let extension = "Origin: chrome-extension://likgccmbimhjbgkjambclfkhldnlhbnn";
    let answer = post(s.port, "/", &[&host(s.port), extension], r#"{"action":"version"}"#);
    assert_eq!(answer.status, 200);
    assert!(answer.body.starts_with(r#"{"listed":false,"keyKnown":true"#), "{}", answer.body);
    let preflight = format!(
        "OPTIONS / HTTP/1.1\r\n{}\r\n{extension}\r\nAccess-Control-Request-Method: POST\r\n\r\n",
        host(s.port)
    );
    let answer = send(s.port, preflight.as_bytes());
    assert_eq!(answer.status, 204);
    assert!(answer.head.contains("Access-Control-Allow-Origin: chrome-extension://"), "{}", answer.head);
    let page = format!("OPTIONS / HTTP/1.1\r\n{}\r\nOrigin: https://example.com\r\n\r\n", host(s.port));
    assert_eq!(send(s.port, page.as_bytes()).status, 403);
}

// The limits.

#[test]
fn a_body_over_64_mb_is_413_before_it_is_read() {
    let s = served(&[]);
    let started = Instant::now();
    let head = format!(
        "POST /v1/decks HTTP/1.1\r\n{}\r\n{}\r\nContent-Length: {}\r\n\r\n",
        host(s.port),
        bearer(),
        64 * 1024 * 1024 + 1
    );
    let answer = send(s.port, head.as_bytes());
    assert_eq!(answer.status, 413);
    assert!(started.elapsed() < Duration::from_secs(2), "answered without waiting for the body");
}

#[test]
fn chunked_is_411() {
    let s = served(&[]);
    let raw = format!(
        "POST /v1/decks HTTP/1.1\r\n{}\r\n{}\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
        host(s.port),
        bearer()
    );
    assert_eq!(send(s.port, raw.as_bytes()).status, 411);
    let raw = format!("POST /v1/decks HTTP/1.1\r\n{}\r\n{}\r\n\r\n", host(s.port), bearer());
    assert_eq!(send(s.port, raw.as_bytes()).status, 411, "no length");
}

#[test]
fn headers_over_16_kb_are_refused() {
    let s = served(&[]);
    let raw =
        format!("POST /v1/decks HTTP/1.1\r\n{}\r\nX-Filler: {}\r\n\r\n", host(s.port), "x".repeat(17 * 1024));
    assert_eq!(send(s.port, raw.as_bytes()).status, 431);
}

#[test]
fn a_slow_request_is_dropped_after_10_s() {
    let s = served_with(&[], Limits { request_time: Duration::from_millis(200), ..Limits::DEFAULT });
    let mut stream = TcpStream::connect(("127.0.0.1", s.port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let started = Instant::now();
    stream.write_all(b"POST /v1/decks HTTP/1.1\r\nHost: 127.0.0.1\r\n").unwrap();
    let mut got = Vec::new();
    let _ = stream.read_to_end(&mut got);
    assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
    assert!(!String::from_utf8_lossy(&got).contains("200"));
}

#[test]
fn the_ninth_connection_waits() {
    let s = served(&[]);
    let idle: Vec<TcpStream> = (0..8).map(|_| TcpStream::connect(("127.0.0.1", s.port)).unwrap()).collect();
    // Give the server time to take all eight.
    std::thread::sleep(Duration::from_millis(200));
    let mut ninth = TcpStream::connect(("127.0.0.1", s.port)).unwrap();
    let request =
        format!("POST /v1/decks HTTP/1.1\r\n{}\r\n{}\r\nContent-Length: 0\r\n\r\n", host(s.port), bearer());
    ninth.write_all(request.as_bytes()).unwrap();
    ninth.set_read_timeout(Some(Duration::from_millis(300))).unwrap();
    let mut first = [0; 1];
    assert!(ninth.read(&mut first).is_err(), "waits while eight are open");
    idle[0].shutdown(Shutdown::Both).unwrap();
    ninth.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut got = Vec::new();
    ninth.read_to_end(&mut got).unwrap();
    assert!(String::from_utf8_lossy(&got).starts_with("HTTP/1.1 200"));
}

#[test]
fn a_port_in_use_says_so() {
    let taken = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port();
    let library = Library::open_in_memory(Box::new(ManualClock::new(0))).unwrap();
    let config = Arc::new(RwLock::new(Config { port, ..config(&[]) }));
    let refused = serve(Arc::clone(&config), Arc::new(Direct::new(library)), None, Limits::DEFAULT);
    assert!(matches!(refused, Err(ServeError::PortInUse(p)) if p == port));
    let library = Library::open_in_memory(Box::new(ManualClock::new(0))).unwrap();
    let switch = Switch::new(config, Arc::new(Direct::new(library)), None, Limits::DEFAULT);
    assert_eq!(switch.apply(), State::PortInUse(port));
}

#[test]
fn config_is_written_for_you_alone() {
    let dir = tempfile::tempdir().unwrap();
    let fresh = Config::load(dir.path()).unwrap();
    assert_eq!((fresh.on, fresh.port, fresh.allowed.len(), fresh.key.len()), (false, 8765, 0, 64));
    assert!(fresh.key.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_ne!(Config::load(dir.path()).unwrap().key, fresh.key, "a fresh key each time until saved");
    let saved = Config { on: true, allowed: vec!["app://obsidian.md".into()], ..fresh };
    saved.save(dir.path()).unwrap();
    assert_eq!(Config::load(dir.path()).unwrap(), saved);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.path().join("connections.json")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    std::fs::write(dir.path().join("connections.json"), "{ not json").unwrap();
    assert!(Config::load(dir.path()).is_err(), "a broken file is an error, not a fresh key");
}

#[test]
fn the_lock_says_whether_kata_is_open() {
    let dir = tempfile::tempdir().unwrap();
    assert!(!kata_is_open(dir.path()), "no lock file");
    let held = std::fs::File::create(dir.path().join(LOCK_FILE)).unwrap();
    assert!(!kata_is_open(dir.path()), "a lock file nobody holds");
    held.lock().unwrap();
    assert!(kata_is_open(dir.path()));
    assert!(kata_is_open(dir.path()), "asking lets go at once");
    drop(held);
    assert!(!kata_is_open(dir.path()));
}

#[test]
fn another_probe_asking_at_the_same_moment_isnt_kata() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::File::create(dir.path().join(LOCK_FILE)).unwrap();
    // Another `kata` asking whether Kata is open, caught mid-question.
    let probe = std::fs::File::open(dir.path().join(LOCK_FILE)).unwrap();
    probe.try_lock_shared().unwrap();
    assert!(!kata_is_open(dir.path()));
}

#[test]
fn stopping_drops_a_request_still_arriving_at_once() {
    let mut s = served(&[]);
    let mut slow = TcpStream::connect(("127.0.0.1", s.port)).unwrap();
    slow.write_all(format!("POST /v1/createDeck HTTP/1.1\r\n{}\r\n", host(s.port)).as_bytes()).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    let started = Instant::now();
    s.server.take().unwrap().stop();
    assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
    slow.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut got = Vec::new();
    let _ = slow.read_to_end(&mut got);
    assert_eq!(got, b"", "dropped unanswered");
    assert_eq!(decks(&s), 0);
}

#[test]
fn a_client_waiting_for_100_continue_is_told_to_go_on() {
    let s = served(&[]);
    let mut stream = TcpStream::connect(("127.0.0.1", s.port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    write!(
        stream,
        "POST /v1/decks HTTP/1.1\r\n{}\r\n{}\r\nExpect: 100-continue\r\nContent-Length: 2\r\n\r\n",
        host(s.port),
        bearer()
    )
    .unwrap();
    let mut first = [0u8; 25];
    stream.read_exact(&mut first).expect("an answer before the body is sent");
    assert_eq!(&first, b"HTTP/1.1 100 Continue\r\n\r\n");
    stream.write_all(b"  ").unwrap();
    let mut rest = String::new();
    stream.read_to_string(&mut rest).unwrap();
    assert!(rest.starts_with("HTTP/1.1 200"), "{rest}");
}

#[test]
fn two_different_lengths_are_refused() {
    let s = served(&[]);
    let answer = post(
        s.port,
        "/v1/createDeck",
        &[&host(s.port), &bearer(), "Content-Length: 99"],
        r#"{"path":"Made"}"#,
    );
    assert_eq!(answer.status, 400);
    assert_eq!(decks(&s), 0);
}

#[test]
fn a_preflight_reply_has_no_length() {
    let s = served(&["https://example.com"]);
    let answer = send(
        s.port,
        format!("OPTIONS / HTTP/1.1\r\n{}\r\nOrigin: https://example.com\r\n\r\n", host(s.port)).as_bytes(),
    );
    assert_eq!(answer.status, 204);
    assert!(!answer.head.to_ascii_lowercase().contains("content-length"), "{}", answer.head);
}

/// Panics on every request, as a bug in the library would.
struct Panics;

impl Backend for Panics {
    fn call(&self, _: &kata_api::Caller, _: Request) -> Result<Response, kata_api::ApiError> {
        panic!("a bug");
    }
}

#[test]
fn a_request_that_panics_gives_its_place_back() {
    let limits = Limits { connections: 1, ..Limits::DEFAULT };
    let server =
        serve(Arc::new(RwLock::new(config(&[]))), Arc::new(Panics), Some(Arc::new(Echo)), limits).unwrap();
    let port = server.port();
    let first = post(port, "/v1/decks", &[&host(port), &bearer()], "");
    assert_eq!(first.status, 0, "the connection closes unanswered");
    // With its one place given back, the next request is read at all.
    let echoed = post(port, "/", &[&host(port)], "{}");
    assert!(echoed.body.contains("listed"), "{}", echoed.body);
    let (done, stopped) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        server.stop();
        let _ = done.send(());
    });
    assert!(stopped.recv_timeout(Duration::from_secs(5)).is_ok(), "stopping finished");
}

/// The `kata` command sends the key only to a server that proves it knows
/// the mark Kata kept beside its port; no key is asked for to prove it.
#[test]
fn a_server_proves_it_knows_its_own_mark_and_no_other() {
    let served = served_with(&[], Limits::DEFAULT);
    let mark = served.server.as_ref().unwrap().mark().to_owned();
    assert!(kata_api::prove::proves(served.port, &mark));
    assert!(!kata_api::prove::proves(served.port, "another server's mark"));
    let other = served_with(&[], Limits::DEFAULT);
    assert_ne!(other.server.as_ref().unwrap().mark(), mark, "each server its own");
}
