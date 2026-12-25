// SPDX-License-Identifier: AGPL-3.0-or-later
//! The local server: HTTP/1.1 on 127.0.0.1 only, one request per connection,
//! a thread each, at most eight at once. Every check is made before the body
//! is read, in this order: the `Host` is this machine's own address (so a
//! website's hostname pointed here is refused); no `key=` in the address
//! (so a key never lands in a log); the `Origin` is one Kata accepts; the
//! key, for Kata's own operations; then the body's length. A refusal before
//! the key says nothing about the library.
//!
//! `POST /v1/<op>` is Kata's own (the body is the operation's params, the
//! key in `Authorization: Bearer`); any other `POST` is the AnkiConnect
//! door, whose key travels in the body.

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::backend::{Backend, Caller};
use crate::config::Config;
use crate::request::{ApiError, Request};

/// The AnkiConnect door: the server checks the address, and the door the
/// key in the body, for each action in it.
pub trait AnkiDoor: Send + Sync {
    /// Answers `body` sent from `origin`. `listed` when the address is on
    /// the allowed list and needs no key; otherwise each action must carry
    /// `key`.
    fn answer(
        &self,
        body: &[u8],
        origin: Option<&str>,
        listed: bool,
        key: &str,
        backend: &dyn Backend,
    ) -> Vec<u8>;
}

/// How much one request may ask of the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// From connecting to the last byte of the body.
    pub request_time: Duration,
    /// A 20 MB image in base64 is 27 MB.
    pub body_bytes: usize,
    pub header_bytes: usize,
    /// Connections served at once; the next waits.
    pub connections: usize,
}

impl Limits {
    pub const DEFAULT: Self = Self {
        request_time: Duration::from_secs(10),
        body_bytes: 64 * 1024 * 1024,
        header_bytes: 16 * 1024,
        connections: 8,
    };
}

/// Why the server couldn't start.
#[derive(Debug)]
pub enum ServeError {
    /// Another app listens there (Anki with AnkiConnect, perhaps).
    PortInUse(u16),
    Io(io::Error),
}

/// How long a reply may take to be taken in by its client.
const WRITE_TIME: Duration = Duration::from_secs(30);

/// Body bytes made room for before they arrive.
const BODY_ROOM: usize = 1024 * 1024;

/// Header lines read, at most.
const MAX_HEADERS: usize = 48;

/// Connections being answered, and the wait for one to end.
#[derive(Default)]
struct Slots {
    busy: Mutex<usize>,
    freed: Condvar,
    /// Each connection's stream, by number: stopping ends their reading, so
    /// a request still arriving is dropped at once, not waited for.
    #[cfg_attr(
        target_arch = "wasm32",
        expect(clippy::zero_sized_map_values, reason = "a browser has no TCP; the server never runs there")
    )]
    open: Mutex<HashMap<u64, TcpStream>>,
}

impl Slots {
    fn busy(&self) -> std::sync::MutexGuard<'_, usize> {
        self.busy.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits for a free slot (or the server stopping), then takes it.
    fn take(&self, most: usize, stopping: &AtomicBool) {
        let mut busy = self.busy();
        while *busy >= most && !stopping.load(Ordering::SeqCst) {
            busy = self.freed.wait(busy).unwrap_or_else(PoisonError::into_inner);
        }
        *busy += 1;
    }

    fn give_back(&self) {
        *self.busy() -= 1;
        self.freed.notify_all();
    }

    #[cfg_attr(
        target_arch = "wasm32",
        expect(clippy::zero_sized_map_values, reason = "a browser has no TCP; the server never runs there")
    )]
    fn open(&self) -> std::sync::MutexGuard<'_, HashMap<u64, TcpStream>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Ends the reading of every connection: one whose request is still
    /// arriving reads no more, and one whose request is read is answered.
    fn stop_reading(&self) {
        for stream in self.open().values() {
            drop(stream.shutdown(Shutdown::Read));
        }
    }

    /// Waits until every connection taken has ended.
    fn drain(&self) {
        let mut busy = self.busy();
        while *busy > 0 {
            busy = self.freed.wait(busy).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// What every connection shares.
struct Context {
    config: Arc<RwLock<Config>>,
    backend: Arc<dyn Backend>,
    door: Option<Arc<dyn AnkiDoor>>,
    limits: Limits,
    port: u16,
    /// What it proves it knows (`prove`).
    mark: String,
}

/// A running server.
pub struct ServerHandle {
    port: u16,
    mark: String,
    stopping: Arc<AtomicBool>,
    slots: Arc<Slots>,
    accepting: Option<JoinHandle<()>>,
}

impl ServerHandle {
    /// The port it listens on.
    #[must_use]
    pub const fn port(&self) -> u16 {
        self.port
    }

    /// Its mark, made when it started, which it proves it knows; kept
    /// beside its port for the `kata` command.
    #[must_use]
    pub fn mark(&self) -> &str {
        &self.mark
    }

    /// Stops listening, and waits for the requests under way to be
    /// answered.
    pub fn stop(mut self) {
        {
            // Under the slots' lock, so an acceptor about to wait for a
            // slot either sees the flag or is waiting when told.
            let _busy = self.slots.busy();
            self.stopping.store(true, Ordering::SeqCst);
        }
        self.slots.freed.notify_all();
        // Wake the accepting thread, which waits in `accept`.
        drop(TcpStream::connect((Ipv4Addr::LOCALHOST, self.port)));
        if let Some(accepting) = self.accepting.take() {
            drop(accepting.join());
        }
        self.slots.stop_reading();
        self.slots.drain();
    }
}

/// Listens on 127.0.0.1 at the configured port (0 for any free one), and
/// answers on threads of its own until stopped.
///
/// # Errors
/// `PortInUse` when another app listens there; `Io` for anything else.
pub fn serve(
    config: Arc<RwLock<Config>>,
    backend: Arc<dyn Backend>,
    door: Option<Arc<dyn AnkiDoor>>,
    limits: Limits,
) -> Result<ServerHandle, ServeError> {
    let wanted = config.read().unwrap_or_else(PoisonError::into_inner).port;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, wanted)).map_err(|e| match e.kind() {
        io::ErrorKind::AddrInUse => ServeError::PortInUse(wanted),
        _ => ServeError::Io(e),
    })?;
    let port = listener.local_addr().map_err(ServeError::Io)?.port();
    let stopping = Arc::new(AtomicBool::new(false));
    let slots = Arc::new(Slots::default());
    let mark = crate::prove::new_mark().map_err(ServeError::Io)?;
    let context = Arc::new(Context { config, backend, door, limits, port, mark: mark.clone() });
    let accepting = {
        let (stopping, slots) = (Arc::clone(&stopping), Arc::clone(&slots));
        thread::Builder::new()
            .name("kata-api".into())
            .spawn(move || accept(&listener, &context, &stopping, &slots))
            .map_err(ServeError::Io)?
    };
    Ok(ServerHandle { port, mark, stopping, slots, accepting: Some(accepting) })
}

fn accept(listener: &TcpListener, context: &Arc<Context>, stopping: &AtomicBool, slots: &Arc<Slots>) {
    for number in 0_u64.. {
        slots.take(context.limits.connections, stopping);
        let accepted = listener.accept();
        if stopping.load(Ordering::SeqCst) {
            slots.give_back();
            return;
        }
        let Ok((stream, _)) = accepted else {
            slots.give_back();
            continue;
        };
        // Kept before its thread starts, so stopping always finds it.
        if let Ok(kept) = stream.try_clone() {
            slots.open().insert(number, kept);
        }
        let (context, held) = (Arc::clone(context), Arc::clone(slots));
        let spawned = thread::Builder::new().name("kata-api-request".into()).spawn(move || {
            let _place = Place { slots: held, number };
            answer(stream, &context);
        });
        if spawned.is_err() {
            // No thread to answer on: the connection went with it.
            slots.open().remove(&number);
            slots.give_back();
        }
    }
}

/// A request's place among the slots, given back when its thread ends,
/// a panic included.
struct Place {
    slots: Arc<Slots>,
    number: u64,
}

impl Drop for Place {
    fn drop(&mut self) {
        self.slots.open().remove(&self.number);
        self.slots.give_back();
    }
}

/// A reply, its status and body, and the address it may be read from.
struct Reply {
    status: u16,
    body: Vec<u8>,
    origin: Option<String>,
    preflight: bool,
}

impl Reply {
    fn bare(status: u16) -> Self {
        Self { status, body: Vec::new(), origin: None, preflight: false }
    }

    fn json(status: u16, value: &Value, origin: Option<String>) -> Self {
        Self { status, body: value.to_string().into_bytes(), origin, preflight: false }
    }
}

const fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        411 => "Length Required",
        413 => "Content Too Large",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        _ => "Service Unavailable",
    }
}

fn write_reply(stream: &mut TcpStream, reply: &Reply) {
    let mut head = format!("HTTP/1.1 {} {}\r\nConnection: close\r\n", reply.status, reason(reply.status));
    // A 204 carries no length (RFC 9110, 8.6).
    if reply.status != 204 {
        head.push_str("Content-Length: ");
        head.push_str(&reply.body.len().to_string());
        head.push_str("\r\n");
    }
    if !reply.body.is_empty() {
        head.push_str("Content-Type: application/json\r\n");
    }
    if let Some(origin) = &reply.origin {
        head.push_str("Access-Control-Allow-Origin: ");
        head.push_str(origin);
        head.push_str("\r\nVary: Origin\r\n");
        if reply.preflight {
            head.push_str(
                "Access-Control-Allow-Methods: POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type, Authorization, Kata-Assistant\r\nAccess-Control-Max-Age: 600\r\n",
            );
        }
    }
    head.push_str("\r\n");
    // A client that stops reading can't hold its place, and stopping, for ever.
    drop(stream.set_write_timeout(Some(WRITE_TIME)));
    drop(stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(&reply.body)));
    drop(stream.flush());
    drop(stream.shutdown(Shutdown::Write));
}

/// Reads with what is left of the request's time; `None` once it is spent.
fn read_some(stream: &mut TcpStream, deadline: Instant, buf: &mut [u8]) -> Option<usize> {
    let left = deadline.checked_duration_since(Instant::now()).filter(|d| !d.is_zero())?;
    stream.set_read_timeout(Some(left)).ok()?;
    match stream.read(buf) {
        Ok(0) | Err(_) => None,
        Ok(n) => Some(n),
    }
}

/// The request's head, as read.
struct Head {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    /// Bytes read past the head: the body's start.
    rest: Vec<u8>,
}

impl Head {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

enum HeadRead {
    Head(Head),
    TooLarge,
    Bad,
    /// The connection ended, or ran out of time: dropped without a reply.
    Gone,
}

fn read_head(stream: &mut TcpStream, deadline: Instant, limit: usize) -> HeadRead {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 4096];
    loop {
        let mut headers = [httparse::EMPTY_HEADER; MAX_HEADERS];
        let mut request = httparse::Request::new(&mut headers);
        match request.parse(&buf) {
            Ok(httparse::Status::Complete(len)) if len > limit => return HeadRead::TooLarge,
            Ok(httparse::Status::Complete(len)) => {
                let head = Head {
                    method: request.method.unwrap_or_default().to_owned(),
                    path: request.path.unwrap_or_default().to_owned(),
                    headers: request
                        .headers
                        .iter()
                        .map(|h| (h.name.to_owned(), String::from_utf8_lossy(h.value).into_owned()))
                        .collect(),
                    rest: buf[len..].to_vec(),
                };
                return HeadRead::Head(head);
            }
            Ok(httparse::Status::Partial) if buf.len() > limit => return HeadRead::TooLarge,
            Ok(httparse::Status::Partial) => {}
            Err(httparse::Error::TooManyHeaders) => return HeadRead::TooLarge,
            Err(_) => return HeadRead::Bad,
        }
        let Some(n) = read_some(stream, deadline, &mut chunk) else { return HeadRead::Gone };
        buf.extend_from_slice(&chunk[..n]);
    }
}

/// Who may connect from an address (decision 138).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Admit {
    Refused,
    /// No address (the `kata` command, a script) or a browser extension:
    /// the key is needed.
    WithKey,
    /// On the allowed list: no key needed.
    Listed,
}

fn admit(origin: Option<&str>, allowed: &[String]) -> Admit {
    let Some(origin) = origin else { return Admit::WithKey };
    if origin != "null" && allowed.iter().any(|a| a == origin) {
        return Admit::Listed;
    }
    let extension = ["chrome-extension://", "moz-extension://", "safari-web-extension://"]
        .iter()
        .any(|scheme| origin.starts_with(scheme) && origin.len() > scheme.len());
    if extension { Admit::WithKey } else { Admit::Refused }
}

/// Equal, taking as long whatever bytes differ.
pub(crate) fn same_key(sent: &str, key: &str) -> bool {
    let (sent, key) = (sent.as_bytes(), key.as_bytes());
    sent.len() == key.len() && !key.is_empty() && sent.iter().zip(key).fold(0, |d, (a, b)| d | (a ^ b)) == 0
}

fn answer(mut stream: TcpStream, context: &Context) {
    let deadline = Instant::now() + context.limits.request_time;
    let head = match read_head(&mut stream, deadline, context.limits.header_bytes) {
        HeadRead::Head(head) => head,
        HeadRead::TooLarge => return write_reply(&mut stream, &Reply::bare(431)),
        HeadRead::Bad => return write_reply(&mut stream, &Reply::bare(400)),
        HeadRead::Gone => return,
    };
    let Some(reply) = checked(&mut stream, deadline, context, head) else { return };
    write_reply(&mut stream, &reply);
}

/// The reply to a request whose head is read; `None` to drop it unanswered.
fn checked(stream: &mut TcpStream, deadline: Instant, context: &Context, head: Head) -> Option<Reply> {
    let port = context.port;
    let host_ok = head
        .header("Host")
        .is_some_and(|h| h == format!("127.0.0.1:{port}") || h == format!("localhost:{port}"));
    if !host_ok {
        return Some(Reply::bare(403));
    }
    if head.path.to_ascii_lowercase().contains("key=") {
        return Some(Reply::bare(400));
    }
    let config = context.config.read().unwrap_or_else(PoisonError::into_inner).clone();
    let origin = head.header("Origin").map(str::to_owned);
    let admitted = admit(origin.as_deref(), &config.allowed);
    if admitted == Admit::Refused {
        return Some(Reply::bare(403));
    }
    if head.method == "OPTIONS" {
        return Some(Reply { status: 204, body: Vec::new(), origin, preflight: true });
    }
    if head.method != "POST" {
        return Some(Reply { origin, ..Reply::bare(405) });
    }
    let own = head.path.strip_prefix("/v1/").map(str::to_owned);
    if own.is_some() {
        let sent = head.header("Authorization").and_then(|a| a.strip_prefix("Bearer ")).unwrap_or("");
        if !same_key(sent.trim(), &config.key) {
            return Some(Reply { origin, ..Reply::bare(401) });
        }
    }
    if head.header("Transfer-Encoding").is_some() {
        return Some(Reply { origin, ..Reply::bare(411) });
    }
    let Some(length) = head.header("Content-Length") else {
        return Some(Reply { origin, ..Reply::bare(411) });
    };
    if head.headers.iter().any(|(n, v)| n.eq_ignore_ascii_case("Content-Length") && v.trim() != length.trim())
    {
        return Some(Reply { origin, ..Reply::bare(400) });
    }
    let Ok(length) = length.trim().parse::<usize>() else {
        return Some(Reply { origin, ..Reply::bare(400) });
    };
    let proving = head.path == crate::prove::PROVE_PATH;
    if length > context.limits.body_bytes || (proving && length > crate::prove::MOST_CHALLENGE_BYTES) {
        return Some(Reply { origin, ..Reply::bare(413) });
    }
    let caller_name = head.header("Kata-Assistant").map(str::to_owned);
    // Every check before the body is passed: a client waiting to be told
    // so (curl, for a body over 1 KB) sends it now.
    if head.header("Expect").is_some_and(|e| e.trim().eq_ignore_ascii_case("100-continue"))
        && head.rest.len() < length
    {
        drop(stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n"));
    }
    let body = read_body(stream, deadline, head.rest, length)?;
    if proving {
        let challenge = String::from_utf8_lossy(&body);
        return Some(Reply::json(
            200,
            &json!({ "proof": crate::prove::proof(&context.mark, &challenge) }),
            origin,
        ));
    }
    Some(match own {
        Some(op) => own_operation(context, &op, &body, caller_name, origin),
        None => match &context.door {
            Some(door) => Reply {
                status: 200,
                body: door.answer(
                    &body,
                    origin.as_deref(),
                    admitted == Admit::Listed,
                    &config.key,
                    context.backend.as_ref(),
                ),
                origin,
                preflight: false,
            },
            None => Reply { origin, ..Reply::bare(404) },
        },
    })
}

fn read_body(stream: &mut TcpStream, deadline: Instant, mut body: Vec<u8>, length: usize) -> Option<Vec<u8>> {
    body.truncate(length);
    // Room grows as bytes arrive: a body declared large and never sent
    // holds no more than this.
    body.reserve((length - body.len()).min(BODY_ROOM));
    let mut chunk = vec![0u8; 64 * 1024];
    while body.len() < length {
        let want = (length - body.len()).min(chunk.len());
        let n = read_some(stream, deadline, &mut chunk[..want])?;
        body.extend_from_slice(&chunk[..n]);
    }
    Some(body)
}

const fn status_of(error: &ApiError) -> u16 {
    match error {
        ApiError::BadInput(_) => 400,
        ApiError::NotFound(_) => 404,
        ApiError::TooLarge { .. } => 413,
        ApiError::Unsupported(_) => 501,
        ApiError::Busy(_) => 503,
        ApiError::Failed(_) => 500,
    }
}

fn refused(error: &ApiError, origin: Option<String>) -> Reply {
    Reply::json(status_of(error), &json!({ "error": error.wire() }), origin)
}

/// `POST /v1/<op>`: the body is the operation's params, none for an
/// operation that takes none.
fn own_operation(
    context: &Context,
    op: &str,
    body: &[u8],
    assistant: Option<String>,
    origin: Option<String>,
) -> Reply {
    let params: Value = if body.iter().all(u8::is_ascii_whitespace) {
        Value::Null
    } else {
        match serde_json::from_slice(body) {
            Ok(params) => params,
            Err(e) => return refused(&ApiError::BadInput(format!("The body isn't JSON: {e}.")), origin),
        }
    };
    let mut wire = json!({ "op": op });
    if !params.is_null() {
        wire["params"] = params;
    }
    let request: Request = match serde_json::from_value(wire) {
        Ok(request) => request,
        Err(e) => return refused(&ApiError::BadInput(format!("Kata can't read that request: {e}.")), origin),
    };
    let caller = assistant.map_or(Caller::Cli, |name| Caller::Assistant { name });
    match context.backend.call(&caller, request) {
        Ok(response) => match serde_json::to_value(&response) {
            Ok(value) => Reply::json(200, &value, origin),
            Err(e) => refused(&ApiError::Failed(e.to_string()), origin),
        },
        Err(error) => refused(&error, origin),
    }
}

/// Where the server stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Off,
    Listening(u16),
    PortInUse(u16),
    /// It couldn't start for another reason.
    Failed,
}

/// The server, started and stopped to match the connections: what Settings ›
/// Connections turns on and off.
pub struct Switch {
    config: Arc<RwLock<Config>>,
    backend: Arc<dyn Backend>,
    door: Option<Arc<dyn AnkiDoor>>,
    limits: Limits,
    running: Mutex<(Option<ServerHandle>, State)>,
}

impl Switch {
    #[must_use]
    pub fn new(
        config: Arc<RwLock<Config>>,
        backend: Arc<dyn Backend>,
        door: Option<Arc<dyn AnkiDoor>>,
        limits: Limits,
    ) -> Self {
        Self { config, backend, door, limits, running: Mutex::new((None, State::Off)) }
    }

    fn running(&self) -> std::sync::MutexGuard<'_, (Option<ServerHandle>, State)> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts, stops or restarts the server to match the connections now;
    /// where it stands after.
    pub fn apply(&self) -> State {
        let mut running = self.running();
        let (on, port) = {
            let config = self.config.read().unwrap_or_else(PoisonError::into_inner);
            (config.on, config.port)
        };
        let listening_there = running.0.as_ref().is_some_and(|s| s.port() == port);
        if on && listening_there {
            return running.1;
        }
        if let Some(server) = running.0.take() {
            server.stop();
        }
        running.1 = if on {
            match serve(Arc::clone(&self.config), Arc::clone(&self.backend), self.door.clone(), self.limits) {
                Ok(server) => {
                    let state = State::Listening(server.port());
                    running.0 = Some(server);
                    state
                }
                Err(ServeError::PortInUse(port)) => State::PortInUse(port),
                Err(ServeError::Io(_)) => State::Failed,
            }
        } else {
            State::Off
        };
        running.1
    }

    /// The port it listens on now, with its server's mark.
    pub fn listening(&self) -> Option<(u16, String)> {
        self.running().0.as_ref().map(|server| (server.port(), server.mark().to_owned()))
    }

    /// Where the server stands.
    pub fn state(&self) -> State {
        self.running().1
    }

    /// Stops the server, waiting for the requests under way.
    pub fn stop(&self) {
        let mut running = self.running();
        if let Some(server) = running.0.take() {
            server.stop();
        }
        running.1 = State::Off;
    }
}
