// SPDX-License-Identifier: AGPL-3.0-or-later
//! How the `kata` command knows a port is this Kata's before it sends the
//! key. Each server has a random mark, kept beside its port in Kata's
//! folder. Asked with a fresh random challenge, only a server that knows
//! the mark can answer with the challenge's proof; a program holding a
//! port Kata left (a record it couldn't clear) can't, and never hears the
//! key. The challenge is new each time, so an answer once heard is no use
//! again.

use std::fmt::Write as _;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use serde_json::Value;
use sha2::{Digest, Sha256};

/// Where a server is asked to prove itself; no key is needed there.
pub const PROVE_PATH: &str = "/kata/prove";

/// The longest challenge a server reads.
pub const MOST_CHALLENGE_BYTES: usize = 256;

/// How long a server has to prove itself, all told: a program sending
/// its answer a byte at a time gets no longer.
const PROVE_TIME: Duration = Duration::from_secs(2);

/// A new random mark, or challenge: 32 bytes, in hex.
///
/// # Errors
/// When the system has no randomness to give.
pub fn new_mark() -> io::Result<String> {
    crate::config::new_key()
}

/// The proof of `challenge` under `mark`: HMAC-SHA-256, in hex.
#[must_use]
pub fn proof(mark: &str, challenge: &str) -> String {
    const BLOCK: usize = 64;
    let mut key = [0u8; BLOCK];
    let mark = mark.as_bytes();
    if mark.len() > BLOCK {
        key[..32].copy_from_slice(&Sha256::digest(mark));
    } else {
        key[..mark.len()].copy_from_slice(mark);
    }
    let padded = |byte: u8| key.map(|k| k ^ byte);
    let inner = Sha256::new().chain_update(padded(0x36)).chain_update(challenge.as_bytes()).finalize();
    let outer = Sha256::new().chain_update(padded(0x5c)).chain_update(inner).finalize();
    outer.iter().fold(String::with_capacity(64), |mut hex, b| {
        let _ = write!(hex, "{b:02x}");
        hex
    })
}

/// Whether the server on `port` knows `mark`: asked with a fresh
/// challenge, it answers with that challenge's proof. Anything else (no
/// answer, a wrong one, no randomness here) is no.
#[must_use]
pub fn proves(port: u16, mark: &str) -> bool {
    let Ok(challenge) = new_mark() else { return false };
    asked(port, &challenge).is_some_and(|answer| answer == proof(mark, &challenge))
}

fn asked(port: u16, challenge: &str) -> Option<String> {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let by = Instant::now() + PROVE_TIME;
    let left = || by.checked_duration_since(Instant::now()).filter(|left| !left.is_zero());
    let mut stream = TcpStream::connect_timeout(&address, PROVE_TIME).ok()?;
    stream.set_write_timeout(left()).ok()?;
    let request = format!(
        "POST {PROVE_PATH} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{challenge}",
        challenge.len()
    );
    stream.write_all(request.as_bytes()).ok()?;
    // A proof's answer is short: more than this is no server of Kata's.
    let mut reply = Vec::new();
    let mut chunk = [0u8; 512];
    loop {
        stream.set_read_timeout(Some(left()?)).ok()?;
        match stream.read(&mut chunk).ok()? {
            0 => break,
            n if reply.len() + n > 4096 => return None,
            n => reply.extend_from_slice(&chunk[..n]),
        }
    }
    let mut headers = [httparse::EMPTY_HEADER; 32];
    let mut parsed = httparse::Response::new(&mut headers);
    let httparse::Status::Complete(len) = parsed.parse(&reply).ok()? else { return None };
    if parsed.code != Some(200) {
        return None;
    }
    let answer: Value = serde_json::from_slice(&reply[len..]).ok()?;
    answer.get("proof").and_then(Value::as_str).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_port_that_answers_a_byte_at_a_time_is_given_up_on_in_time() {
        let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            for _ in 0..40 {
                if stream.write_all(b"H").is_err() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        });
        let started = std::time::Instant::now();
        assert!(!proves(port, "mark"));
        assert!(started.elapsed() < Duration::from_secs(4), "{:?}", started.elapsed());
    }

    #[test]
    fn the_proof_is_hmac_sha_256() {
        // RFC 4231, test case 2.
        assert_eq!(
            proof("Jefe", "what do ya want for nothing?"),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }
}
