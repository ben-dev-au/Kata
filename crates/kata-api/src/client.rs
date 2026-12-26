// SPDX-License-Identifier: AGPL-3.0-or-later
//! Kata's own operations over the local server, for the `kata` command and
//! the assistants' door while Kata is open: one request a connection, as
//! the server takes them, the key in `Authorization`.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::Duration;

use serde_json::Value;

use crate::backend::{Backend, Caller};
use crate::config::Config;
use crate::request::{ApiError, Request, Response};

/// How long to wait for Kata to take the connection.
const CONNECT_TIME: Duration = Duration::from_secs(2);

/// How long Kata may take over each part of a request.
#[derive(Clone, Copy)]
struct Times {
    /// For the answer: an import of a large file is the longest.
    answer: Duration,
    /// For Kata to take each part sent: it reads a request whole before
    /// doing anything with it, so a pause this long means it never will.
    send: Duration,
}

impl Times {
    const DEFAULT: Self = Self { answer: Duration::from_secs(600), send: Duration::from_secs(30) };
}

/// The most an assistant's name sent in a header may hold.
const NAME_CHARS: usize = 120;

/// The local server, as `connections.json` describes it.
pub struct Client {
    config: Config,
}

impl Client {
    #[must_use]
    pub const fn new(config: Config) -> Self {
        Self { config }
    }
}

impl Backend for Client {
    fn call(&self, caller: &Caller, request: Request) -> Result<Response, ApiError> {
        call(&self.config, caller, &request)
    }
}

fn lost(e: &std::io::Error) -> ApiError {
    ApiError::Busy(format!("Kata stopped answering ({e}); try again in a moment."))
}

/// `request` answered by the Kata `config` describes.
///
/// # Errors
/// The request refused, in Kata's words; `Busy` when Kata can't be
/// reached.
pub fn call(config: &Config, caller: &Caller, request: &Request) -> Result<Response, ApiError> {
    call_within(config, caller, request, Times::DEFAULT)
}

fn call_within(
    config: &Config,
    caller: &Caller,
    request: &Request,
    times: Times,
) -> Result<Response, ApiError> {
    let wire = serde_json::to_value(request).map_err(|e| ApiError::Failed(e.to_string()))?;
    let op = wire.get("op").and_then(Value::as_str).unwrap_or_default();
    let body = wire.get("params").map_or_else(String::new, Value::to_string);
    // Kata refuses it unread, and the refusal can be lost while the body is
    // still being sent: said here instead.
    let most = crate::server::Limits::DEFAULT.body_bytes;
    if body.len() > most {
        return Err(ApiError::BadInput(format!(
            "This request is {} MB, and Kata takes at most {} MB in one: send fewer cards, or a smaller image, at a time.",
            body.len().div_ceil(1024 * 1024),
            most / (1024 * 1024)
        )));
    }
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, config.port));
    let mut stream = TcpStream::connect_timeout(&address, CONNECT_TIME).map_err(|e| {
        ApiError::Busy(format!(
            "Kata isn't answering on 127.0.0.1:{} ({e}); try again in a moment.",
            config.port
        ))
    })?;
    stream.set_read_timeout(Some(times.answer)).map_err(|e| lost(&e))?;
    stream.set_write_timeout(Some(times.send)).map_err(|e| lost(&e))?;
    let mut head = format!(
        "POST /v1/{op} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        config.port,
        config.key,
        body.len()
    );
    if let Caller::Assistant { name } = caller {
        // Only what a header can hold: no line breaks, nothing unprintable.
        let name: String = name.chars().filter(|c| !c.is_control()).take(NAME_CHARS).collect();
        head.push_str("Kata-Assistant: ");
        head.push_str(&name);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    stream
        .write_all(head.as_bytes())
        .and_then(|()| stream.write_all(body.as_bytes()))
        .map_err(|e| lost(&e))?;
    let mut reply = Vec::new();
    stream.read_to_end(&mut reply).map_err(|e| lost(&e))?;
    let mut headers = [httparse::EMPTY_HEADER; 32];
    let mut parsed = httparse::Response::new(&mut headers);
    let Ok(httparse::Status::Complete(len)) = parsed.parse(&reply) else {
        return Err(ApiError::Failed("Kata's answer couldn't be read.".into()));
    };
    let status = parsed.code.unwrap_or_default();
    let body = &reply[len..];
    match status {
        200 => {
            let value: Value = if body.is_empty() {
                Value::Null
            } else {
                serde_json::from_slice(body)
                    .map_err(|e| ApiError::Failed(format!("Kata's answer couldn't be read: {e}.")))?
            };
            Response::read(request, value)
                .map_err(|e| ApiError::Failed(format!("Kata's answer couldn't be read: {e}.")))
        }
        401 => Err(ApiError::Unsupported(
            "Kata refused the key in connections.json; open Settings › Connections to see the key in use."
                .into(),
        )),
        // Kata's own refusals are JSON; anything else is told by its status.
        _ => Err(serde_json::from_slice::<Value>(body)
            .ok()
            .and_then(|v| v.get("error").map(ApiError::from_wire))
            .unwrap_or_else(|| ApiError::Failed(format!("Kata refused the request ({status}).")))),
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::time::{Duration, Instant};

    use super::*;
    use crate::checks::CardInput;

    /// Kata taking the connection but never reading it (hung, or another
    /// program on the port) ends the send in time, not never.
    #[test]
    fn a_send_nothing_reads_gives_up() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let held = std::thread::spawn(move || listener.accept().map(|(stream, _)| stream));
        let config = Config { on: true, port, key: "k".repeat(64), allowed: Vec::new() };
        // More than the system buffers between the two ends.
        let front = "x".repeat(32 * 1024 * 1024);
        let card = CardInput {
            kind: kata_core::model::CardKind::Basic,
            front,
            back: String::new(),
            extra: String::new(),
            choices: Vec::new(),
            tags: Vec::new(),
        };
        let request = Request::AddCards { deck: "D".into(), cards: vec![card], draft: None };
        let started = Instant::now();
        let times = Times { send: Duration::from_millis(300), ..Times::DEFAULT };
        let answer = call_within(&config, &Caller::Cli, &request, times);
        assert!(matches!(answer, Err(ApiError::Busy(_))), "{answer:?}");
        assert!(started.elapsed() < Duration::from_secs(20), "{:?}", started.elapsed());
        drop(held.join());
    }
}
