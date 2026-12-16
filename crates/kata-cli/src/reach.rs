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
    let library = Library::open(&folder.join(LIBRARY_FILE), Box::new(SystemClock))
        .map_err(|e| ApiError::Failed(format!("Kata's library can't be opened: {e}.")))?;
    Ok(Box::new(Direct::in_folder(library, folder)))
}
