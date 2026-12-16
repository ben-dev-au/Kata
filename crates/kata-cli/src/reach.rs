// SPDX-License-Identifier: AGPL-3.0-or-later
//! Reaching the library (decision 136): with Kata open, only through its
//! local server, and with Connections off not at all; with Kata closed,
//! the library file itself.

use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use kata_api::client::Client;
use kata_api::config::Config;
use kata_api::lock::kata_is_open;
use kata_api::{ApiError, Backend, Direct, LIBRARY_FILE};
use kata_core::clock::SystemClock;
use kata_core::store::Library;

pub const CONNECTIONS_OFF: &str =
    "Kata is open with Connections off. Turn them on in You › Connections, or quit Kata.";

/// How long to wait for a Kata that is opening to start listening.
const OPENING_TIME: Duration = Duration::from_secs(10);
const LOOK_EVERY: Duration = Duration::from_millis(100);

/// Kata's folder: `KATA_FOLDER` when set, else where the Mac app keeps it.
///
/// # Errors
/// When neither is known.
pub fn folder() -> Result<PathBuf, ApiError> {
    if let Some(folder) = std::env::var_os("KATA_FOLDER").filter(|f| !f.is_empty()) {
        return Ok(PathBuf::from(folder));
    }
    let home = std::env::var_os("HOME").filter(|h| !h.is_empty());
    let home = home
        .ok_or_else(|| ApiError::Failed("No home folder is set, so Kata's folder can't be found.".into()))?;
    Ok(Path::new(&home).join("Library/Application Support/au.ben-dev.kata"))
}

/// The port Kata says it listens on, when the server there proves it is
/// Kata's. Only that port hears the key: the one Connections names may be
/// another program's, and so may one Kata left without clearing its record.
fn listening(folder: &Path) -> Option<u16> {
    let (port, mark) = kata_api::listening::read(folder)?;
    TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, port)), LOOK_EVERY).ok()?;
    kata_api::prove::proves(port, &mark).then_some(port)
}

/// Where requests go now: Kata's server, or the library opened here.
///
/// # Errors
/// Decision 136's words with Kata open and Connections off; `Busy` when
/// Kata stays open without answering; the library's own when it can't be
/// opened.
pub fn backend(folder: &Path) -> Result<Box<dyn Backend>, ApiError> {
    let started = Instant::now();
    loop {
        while kata_is_open(folder) {
            let config = Config::load(folder)
                .map_err(|e| ApiError::Failed(format!("Kata's connections.json can't be read: {e}.")))?;
            if !config.on {
                return Err(ApiError::Unsupported(CONNECTIONS_OFF.into()));
            }
            if let Some(port) = listening(folder) {
                return Ok(Box::new(Client::new(Config { port, ..config })));
            }
            // Kata may be opening: it holds the lock before it listens.
            if started.elapsed() > OPENING_TIME {
                return Err(ApiError::Busy(format!(
                    "Kata is open but isn't answering on 127.0.0.1:{}; see You › Connections.",
                    config.port
                )));
            }
            thread::sleep(LOOK_EVERY);
        }
        std::fs::create_dir_all(folder)
            .map_err(|e| ApiError::Failed(format!("Kata's folder can't be made: {e}.")))?;
        // A turn Kata waits on before it opens, then a second look: a Kata
        // that opened between the two goes through its server instead.
        let turn = kata_api::lock::direct_turn(folder)
            .map_err(|e| ApiError::Failed(format!("Kata's library can't be reserved: {e}.")))?;
        if kata_is_open(folder) {
            continue;
        }
        let library = Library::open(&folder.join(LIBRARY_FILE), Box::new(SystemClock))
            .map_err(|e| ApiError::Failed(format!("Kata's library can't be opened: {e}.")))?;
        return Ok(Box::new(Turned { direct: Direct::in_folder(library, folder), _turn: turn }));
    }
}

/// The library opened here, with the turn Kata waits on until it's done.
struct Turned {
    direct: Direct,
    _turn: std::fs::File,
}

impl Backend for Turned {
    fn call(
        &self,
        caller: &kata_api::Caller,
        request: kata_api::Request,
    ) -> Result<kata_api::Response, ApiError> {
        self.direct.call(caller, request)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn kata_opening_waits_while_a_command_works_on_the_library_directly() {
        let dir = tempfile::tempdir().unwrap();
        let working = backend(dir.path()).unwrap();
        let (told, waited) = mpsc::channel();
        let folder = dir.path().to_owned();
        let kata =
            thread::spawn(move || told.send(kata_api::lock::wait_for_direct(&folder).unwrap()).unwrap());
        assert!(waited.recv_timeout(Duration::from_millis(300)).is_err(), "Kata waits for the command");
        drop(working);
        assert_eq!(waited.recv_timeout(Duration::from_secs(5)), Ok(true));
        kata.join().unwrap();
    }
}
