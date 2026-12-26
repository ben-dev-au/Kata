// SPDX-License-Identifier: AGPL-3.0-or-later
//! Reaching the library (decision 136): with Kata open, only through its
//! local server, and with Connections off not at all; with Kata closed,
//! the library file itself.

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
    "Kata is open with Connections off. Turn them on in Settings › Connections, or quit Kata.";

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

/// The port Kata says it listens on, and the mark its server proves it
/// knows, when the server there does. Only that port hears the key: the
/// one Connections names may be another program's, and so may one Kata
/// left without clearing its record.
fn listening(folder: &Path) -> Option<(u16, String)> {
    let (port, mark) = kata_api::listening::read(folder)?;
    kata_api::prove::proves(port, &mark).then_some((port, mark))
}

/// Kata's server, asked before each request to prove it is still the one
/// that proved itself: a port Kata left during a command (it quit, or
/// stopped) and another program took never hears the key.
struct Proven {
    client: Client,
    port: u16,
    mark: String,
    folder: PathBuf,
}

impl Backend for Proven {
    fn call(
        &self,
        caller: &kata_api::Caller,
        request: kata_api::Request,
    ) -> Result<kata_api::Response, ApiError> {
        if !kata_api::prove::proves(self.port, &self.mark) {
            // Kata stops listening when Connections go off: say that.
            let off = kata_is_open(&self.folder) && Config::load(&self.folder).is_ok_and(|config| !config.on);
            if off {
                return Err(ApiError::Unsupported(CONNECTIONS_OFF.into()));
            }
            return Err(ApiError::Busy(format!(
                "Kata stopped answering on 127.0.0.1:{}; open it again, or see Settings › Connections.",
                self.port
            )));
        }
        self.client.call(caller, request)
    }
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
            if let Some((port, mark)) = listening(folder) {
                return Ok(Box::new(Proven {
                    client: Client::new(Config { port, ..config }),
                    port,
                    mark,
                    folder: folder.to_owned(),
                }));
            }
            // Kata may be opening: it holds the lock before it listens.
            if started.elapsed() > OPENING_TIME {
                return Err(ApiError::Busy(format!(
                    "Kata is open but isn't answering on 127.0.0.1:{}; see Settings › Connections.",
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
    _turn: Option<std::fs::File>,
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
    use std::net::{Ipv4Addr, TcpStream};
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn kata_opening_waits_while_a_command_works_on_the_library_directly() {
        let dir = tempfile::tempdir().unwrap();
        let working = backend(dir.path()).unwrap();
        let (told, waited) = mpsc::channel();
        let folder = dir.path().to_owned();
        let (noted, noticed) = mpsc::channel();
        let kata = thread::spawn(move || {
            let waiting = move || noted.send(()).unwrap();
            let long = Duration::from_secs(60);
            told.send(kata_api::lock::wait_for_direct_noting(&folder, long, waiting).unwrap()).unwrap();
        });
        noticed.recv_timeout(Duration::from_secs(60)).expect("Kata finds the command at work, and waits");
        assert!(waited.try_recv().is_err(), "still waiting");
        drop(working);
        assert_eq!(waited.recv_timeout(Duration::from_secs(5)), Ok(kata_api::lock::Waited::Finished));
        kata.join().unwrap();
    }

    /// Connections turned off in the middle of a command: the next request
    /// says so, not that Kata stopped.
    #[test]
    fn connections_turned_off_during_a_command_are_named() {
        use std::sync::{Arc, RwLock};

        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let lock = std::fs::File::create(folder.join(kata_api::lock::LOCK_FILE)).unwrap();
        lock.lock().unwrap();
        let config = Config { on: true, port: 0, key: "k".repeat(64), allowed: vec![] };
        let library = Library::open_in_memory(Box::new(SystemClock)).unwrap();
        let server = kata_api::server::serve(
            Arc::new(RwLock::new(config.clone())),
            Arc::new(Direct::new(library)),
            None,
            kata_api::server::Limits::DEFAULT,
        )
        .unwrap();
        let port = server.port();
        Config { port, ..config.clone() }.save(folder).unwrap();
        kata_api::listening::record(folder, Some((port, server.mark()))).unwrap();
        let working = backend(folder).unwrap();
        // As Kata does when Connections go off: it stops listening.
        Config { on: false, port, ..config }.save(folder).unwrap();
        server.stop();
        let refused = working.call(&kata_api::Caller::Cli, kata_api::Request::Decks).err().unwrap();
        assert_eq!(refused.to_string(), CONNECTIONS_OFF);
    }

    /// Kata stops in the middle of a command, and another program takes
    /// its port: the command's next request doesn't give it the key.
    #[test]
    fn the_key_never_goes_to_a_port_kata_left_during_a_command() {
        use std::io::Read;
        use std::net::TcpListener;
        use std::sync::{Arc, Mutex, RwLock};

        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let key = "k".repeat(64);
        let lock = std::fs::File::create(folder.join(kata_api::lock::LOCK_FILE)).unwrap();
        lock.lock().unwrap();
        let config = Config { on: true, port: 0, key: key.clone(), allowed: vec![] };
        let library = Library::open_in_memory(Box::new(SystemClock)).unwrap();
        let server = kata_api::server::serve(
            Arc::new(RwLock::new(config.clone())),
            Arc::new(Direct::new(library)),
            None,
            kata_api::server::Limits::DEFAULT,
        )
        .unwrap();
        let port = server.port();
        Config { port, ..config }.save(folder).unwrap();
        kata_api::listening::record(folder, Some((port, server.mark()))).unwrap();
        let working = backend(folder).unwrap();
        assert!(working.call(&kata_api::Caller::Cli, kata_api::Request::Decks).is_ok());
        server.stop();
        let squatter = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).unwrap();
        let heard = Arc::new(Mutex::new(Vec::new()));
        let hearing = {
            let heard = Arc::clone(&heard);
            thread::spawn(move || {
                for stream in squatter.incoming().take(2) {
                    let Ok(mut stream) = stream else { return };
                    stream.set_read_timeout(Some(Duration::from_millis(300))).unwrap();
                    let mut buffer = vec![0u8; 64 * 1024];
                    while let Ok(n) = stream.read(&mut buffer) {
                        if n == 0 {
                            break;
                        }
                        heard.lock().unwrap().extend_from_slice(&buffer[..n]);
                    }
                }
            })
        };
        assert!(working.call(&kata_api::Caller::Cli, kata_api::Request::Decks).is_err());
        // Wake the listener if the request never came, then read what it heard.
        drop(TcpStream::connect((Ipv4Addr::LOCALHOST, port)));
        drop(TcpStream::connect((Ipv4Addr::LOCALHOST, port)));
        hearing.join().unwrap();
        let heard = String::from_utf8_lossy(&heard.lock().unwrap()).into_owned();
        assert!(!heard.contains(&key), "the key was sent to another program: {heard}");
    }
}
