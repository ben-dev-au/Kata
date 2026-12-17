// SPDX-License-Identifier: AGPL-3.0-or-later
//! You › Connections: the local server other apps reach Kata through, off
//! until turned on, kept in `connections.json` in Kata's folder. Only the
//! Kata holding the folder listens or changes it: a second copy opened
//! beside it does neither.

use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock};

use kata_api::Backend;
use kata_api::config::Config;
use kata_api::server::{AnkiDoor, Limits, State, Switch};
use serde::{Serialize, Serializer};
use tauri::ipc::Channel;

use crate::api_backend::{ApiBackend, Elsewhere, Window};
use crate::commands::CommandError;
use crate::state::Shared;

/// Addresses kept, at most, and each one's length.
const MOST_ALLOWED: usize = 100;
const ADDRESS_CHARS: usize = 200;

/// Below this the system keeps ports for itself.
const LOWEST_PORT: u16 = 1024;

/// Connections as You › Connections shows them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionsView {
    pub on: bool,
    pub port: u16,
    pub key: String,
    pub allowed: Vec<String>,
    #[serde(serialize_with = "state_name")]
    pub state: State,
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde hands a field over by reference")]
fn state_name<S: Serializer>(state: &State, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(match state {
        State::Off => "off",
        State::Listening(_) => "listening",
        State::PortInUse(_) => "portInUse",
        State::Failed => "failed",
    })
}

pub struct Connections {
    folder: PathBuf,
    config: Arc<RwLock<Config>>,
    switch: Switch,
    /// Whether this Kata holds the folder, and so may listen and change it.
    holds: bool,
}

impl Connections {
    /// The connections kept in `folder`, listening if they are on and this
    /// Kata `holds` the folder. A file that can't be read is left alone,
    /// and Connections start off until changed.
    ///
    /// # Errors
    /// When the system has no randomness for a key.
    pub fn start(
        folder: &Path,
        backend: Arc<dyn Backend>,
        door: Option<Arc<dyn AnkiDoor>>,
        holds: bool,
    ) -> std::io::Result<Self> {
        let config = match Config::load(folder) {
            Ok(config) => config,
            Err(_) => Config::fresh()?,
        };
        let config = Arc::new(RwLock::new(config));
        let switch = Switch::new(Arc::clone(&config), backend, door, Limits::DEFAULT);
        if holds {
            switch.apply();
        }
        Ok(Self { folder: folder.to_path_buf(), config, switch, holds })
    }

    fn config(&self) -> Config {
        self.config.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    #[must_use]
    pub fn view(&self) -> ConnectionsView {
        let Config { on, port, key, allowed } = self.config();
        ConnectionsView { on, port, key, allowed, state: self.switch.state() }
    }

    /// Turn the server on or off, on `port`, letting `allowed` connect
    /// without the key; kept before it takes effect.
    ///
    /// # Errors
    /// `BadInput` for a port or address that can't be used; `Failed` when
    /// another Kata holds the folder or the file can't be written. Nothing
    /// changes then.
    pub fn set(&self, on: bool, port: u16, allowed: Vec<String>) -> Result<ConnectionsView, CommandError> {
        if port < LOWEST_PORT {
            return Err(bad(format!("Port {port} is kept for the system; choose one from 1024 to 65535.")));
        }
        let allowed = addresses(allowed)?;
        self.change(|config| {
            config.on = on;
            config.port = port;
            config.allowed = allowed;
        })
    }

    /// A new key; the old one stops working at once.
    ///
    /// # Errors
    /// As [`Connections::set`], or when the system has no randomness.
    pub fn new_key(&self) -> Result<ConnectionsView, CommandError> {
        let key = kata_api::config::new_key().map_err(|e| failed(&e))?;
        self.change(|config| config.key = key)
    }

    fn change(&self, f: impl FnOnce(&mut Config)) -> Result<ConnectionsView, CommandError> {
        if !self.holds {
            return Err(CommandError::Failed {
                message: "another copy of Kata has the library open; change Connections there".into(),
            });
        }
        let mut next = self.config();
        f(&mut next);
        next.save(&self.folder).map_err(|e| failed(&e))?;
        *self.config.write().unwrap_or_else(PoisonError::into_inner) = next;
        self.switch.apply();
        Ok(self.view())
    }

    /// Stop listening, once the requests under way are answered: quitting.
    pub fn stop(&self) {
        self.switch.stop();
    }
}

fn bad(message: String) -> CommandError {
    CommandError::BadInput { message }
}

fn failed(e: &std::io::Error) -> CommandError {
    CommandError::Failed { message: e.to_string() }
}

/// The addresses as kept: trimmed, each an origin (`scheme://host`, a port
/// allowed, no path), once each.
fn addresses(allowed: Vec<String>) -> Result<Vec<String>, CommandError> {
    if allowed.len() > MOST_ALLOWED {
        return Err(bad(format!("At most {MOST_ALLOWED} addresses.")));
    }
    let mut kept: Vec<String> = Vec::with_capacity(allowed.len());
    for address in allowed {
        let address = address.trim();
        if !is_origin(address) {
            let shown: String = address.chars().take(40).collect();
            return Err(bad(format!(
                "`{shown}` isn't an address an app connects from; it looks like `app://obsidian.md` or `http://localhost:3000`."
            )));
        }
        if !kept.iter().any(|k| k == address) {
            kept.push(address.to_owned());
        }
    }
    Ok(kept)
}

fn is_origin(address: &str) -> bool {
    let Some((scheme, host)) = address.split_once("://") else { return false };
    let scheme_ok = scheme.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
    let host_ok = !host.is_empty() && host.chars().all(|c| c.is_ascii_graphic() && !"/?#@\\".contains(c));
    address.chars().count() <= ADDRESS_CHARS && scheme_ok && host_ok
}

/// Connections for the app: the window's channel always, and the
/// connections in `folder` (none without one: the library can't open then).
pub fn manage<R: tauri::Runtime>(
    app: &tauri::App<R>,
    shared: &Arc<Shared>,
    folder: Option<&Path>,
    holds: bool,
) {
    use tauri::Manager;
    let window = Arc::new(Window::default());
    app.manage(Arc::clone(&window));
    let backend = Arc::new(ApiBackend::new(Arc::clone(shared), window));
    if let Some(Ok(connections)) = folder.map(|folder| {
        Connections::start(folder, backend, Some(Arc::new(kata_api::anki::Door::default())), holds)
    }) {
        app.manage(Arc::new(connections));
    }
}

/// Off the main thread: changing Connections may wait for a request under
/// way.
async fn blocking<T: Send + 'static>(
    connections: &Arc<Connections>,
    f: impl FnOnce(&Connections) -> Result<T, CommandError> + Send + 'static,
) -> Result<T, CommandError> {
    let connections = Arc::clone(connections);
    tauri::async_runtime::spawn_blocking(move || f(&connections))
        .await
        .map_err(|e| CommandError::Failed { message: e.to_string() })?
}

/// Connections as they stand.
///
/// # Errors
/// Only if the worker thread fails.
#[tauri::command]
pub async fn connections_get(
    connections: tauri::State<'_, Arc<Connections>>,
) -> Result<ConnectionsView, CommandError> {
    blocking(&connections, |c| Ok(c.view())).await
}

/// Change Connections; see [`Connections::set`].
///
/// # Errors
/// As [`Connections::set`].
#[tauri::command]
pub async fn connections_set(
    connections: tauri::State<'_, Arc<Connections>>,
    on: bool,
    port: u16,
    allowed: Vec<String>,
) -> Result<ConnectionsView, CommandError> {
    blocking(&connections, move |c| c.set(on, port, allowed)).await
}

/// A new key; see [`Connections::new_key`].
///
/// # Errors
/// As [`Connections::new_key`].
#[tauri::command]
pub async fn connections_new_key(
    connections: tauri::State<'_, Arc<Connections>>,
) -> Result<ConnectionsView, CommandError> {
    blocking(&connections, Connections::new_key).await
}

/// The window listens for what other apps change, on `on_event`.
#[tauri::command]
#[expect(clippy::needless_pass_by_value, reason = "Tauri hands a command its arguments by value")]
pub fn watch_library(window: tauri::State<'_, Arc<Window>>, on_event: Channel<Elsewhere>) {
    window.watch(on_event);
}
