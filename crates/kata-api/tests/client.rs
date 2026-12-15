// SPDX-License-Identifier: AGPL-3.0-or-later
//! The client the `kata` command and the MCP server use while Kata is open,
//! against a stand-in server that answers as told.

use std::io::{Read, Write};
use std::net::TcpListener;

use kata_api::client::call;
use kata_api::config::Config;
use kata_api::{Caller, Request};

/// Serves one request with `reply`, on a port of its own; that port and
/// the request as it arrived.
fn answering(reply: &'static str) -> (u16, std::thread::JoinHandle<String>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let served = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut got = vec![0u8; 4096];
        let n = stream.read(&mut got).unwrap();
        stream.write_all(reply.as_bytes()).unwrap();
        String::from_utf8_lossy(&got[..n]).into_owned()
    });
    (port, served)
}

fn config(port: u16) -> Config {
    Config { on: true, port, key: "k".repeat(64), allowed: Vec::new() }
}

#[test]
fn a_refused_key_is_said_so_whatever_the_body() {
    let (port, served) =
        answering("HTTP/1.1 401 Unauthorized\r\nContent-Length: 9\r\nConnection: close\r\n\r\nnot json!");
    let refused = call(&config(port), &Caller::Cli, &Request::Decks).unwrap_err().to_string();
    assert!(refused.contains("refused the key"), "{refused}");
    let asked = served.join().unwrap();
    assert!(asked.contains("Connection: close\r\n"), "{asked}");
}

#[test]
fn a_failure_whose_body_isnt_json_says_its_status() {
    let (port, served) =
        answering("HTTP/1.1 502 Bad Gateway\r\nContent-Length: 6\r\nConnection: close\r\n\r\n<html>");
    let refused = call(&config(port), &Caller::Cli, &Request::Decks).unwrap_err().to_string();
    assert!(refused.contains("502"), "{refused}");
    served.join().unwrap();
}

#[test]
fn a_request_too_large_for_kata_says_so_before_sending() {
    // Nothing listens: the size is told before Kata is reached at all.
    let port = TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port();
    let image = Request::AddMedia { name: "big.png".into(), bytes: vec![0; 50 * 1024 * 1024] };
    let refused = call(&config(port), &Caller::Cli, &image).unwrap_err().to_string();
    assert!(refused.contains("at most 64 MB"), "{refused}");
}
