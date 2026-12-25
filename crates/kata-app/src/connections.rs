// SPDX-License-Identifier: AGPL-3.0-or-later
//! Settings › Connections: the local server other apps reach Kata through, off
//! until turned on, kept in `connections.json` in Kata's folder. Only the
//! Kata holding the folder listens or changes it: a second copy opened
//! beside it does neither.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};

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

/// Connections as Settings › Connections shows them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionsView {
    pub on: bool,
    pub port: u16,
    pub key: String,
    pub allowed: Vec<String>,
    #[serde(serialize_with = "state_name")]
    pub state: State,
    /// Where `kata` installs to, written out in full for an assistant's
    /// settings; `None` with no home folder.
    pub command: Option<String>,
    /// Whether `kata` is there.
    pub installed: bool,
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
    /// Whether this Kata holds the folder now, and so may listen and
    /// change it: not while a library is open in the main one's place.
    holds: AtomicBool,
    /// Held through each change, read to applied: two at once (a new key
    /// while the port changes) would otherwise lose one of them. `true`
    /// once stopped for quitting, so a change waiting behind the stop never
    /// starts listening again.
    changing: Mutex<bool>,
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
        let connections = Self {
            folder: folder.to_path_buf(),
            config,
            switch,
            holds: AtomicBool::new(holds),
            changing: Mutex::new(false),
        };
        if holds {
            connections.apply();
        }
        Ok(connections)
    }

    /// Listens as the connections now say, keeping the port it really
    /// listens on for the `kata` command (none while it changes, and none
    /// when the port is another program's).
    fn apply(&self) {
        self.listening_on(None);
        if let State::Listening(_) = self.switch.apply() {
            let now = self.switch.listening();
            self.listening_on(now.as_ref().map(|(port, mark)| (*port, mark.as_str())));
        }
    }

    fn listening_on(&self, listening: Option<(u16, &str)>) {
        if let Err(e) = kata_api::listening::record(&self.folder, listening) {
            // The command then waits and says Kata isn't answering.
            eprintln!("kata: the port Kata listens on can't be kept: {e}");
        }
    }

    fn config(&self) -> Config {
        self.config.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    #[must_use]
    pub fn view(&self) -> ConnectionsView {
        let Config { on, port, key, allowed } = self.config();
        let home = home();
        let command = home.as_deref().map(command_at);
        let installed = home.as_deref().is_some_and(installed_at);
        ConnectionsView {
            on,
            port,
            key,
            allowed,
            state: self.switch.state(),
            command: command.map(|c| c.display().to_string()),
            installed,
        }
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
        let stopped = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        if !self.holds.load(Ordering::SeqCst) {
            return Err(CommandError::Failed {
                message: "Connections change only where the main library is open: open it here, or change them in the copy of Kata that has it"
                    .into(),
            });
        }
        if *stopped {
            return Err(CommandError::Failed {
                message: "Kata is quitting; Connections can't change now".into(),
            });
        }
        let mut next = self.config();
        f(&mut next);
        next.save(&self.folder).map_err(|e| failed(&e))?;
        *self.config.write().unwrap_or_else(PoisonError::into_inner) = next;
        self.apply();
        Ok(self.view())
    }

    /// Stop listening, once the requests under way are answered: quitting.
    pub fn stop(&self) {
        // Not beside a change, which could keep its port after this clears
        // it, and none after: quitting takes no more requests.
        let mut stopped = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        *stopped = true;
        if self.holds.load(Ordering::SeqCst) {
            self.listening_on(None);
        }
        self.switch.stop();
    }

    /// The folder they are kept in: the main library's.
    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Whether this Kata holds their folder now. Other apps reach the main
    /// library, so Kata answers them only while it has that one open; with
    /// another open, they work on the main library directly. Let go before
    /// the folder is, so nothing answers for a library no longer held, and
    /// taken up once it is held again, saying where it listens.
    pub fn holding(&self, holds: bool) {
        let stopped = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        if *stopped {
            return;
        }
        let held = self.holds.swap(holds, Ordering::SeqCst);
        if holds {
            // As kept: whatever had the main library meanwhile may have
            // changed them. None kept or unreadable, they stay as they were
            // (none kept would read as fresh, with a new key).
            if self.folder.join(kata_api::config::CONFIG_FILE).exists() {
                match Config::load(&self.folder) {
                    Ok(kept) => *self.config.write().unwrap_or_else(PoisonError::into_inner) = kept,
                    Err(e) => eprintln!("kata: the connections kept couldn't be read again: {e}"),
                }
            }
            self.apply();
        } else if held {
            self.listening_on(None);
            self.switch.stop();
        }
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
    let Some((scheme, authority)) = address.split_once("://") else { return false };
    let scheme_ok = scheme.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
    address.chars().count() <= ADDRESS_CHARS && scheme_ok && host_and_port(authority).is_some()
}

/// An origin's `host[:port]` split, or `None` when either is missing or
/// malformed. An IPv6 host is in brackets: `[::1]:5173`.
fn host_and_port(authority: &str) -> Option<(&str, Option<&str>)> {
    let (host, port) = match authority.strip_prefix('[') {
        Some(rest) => {
            let (inside, after) = rest.split_once(']')?;
            let ok =
                !inside.is_empty() && inside.chars().all(|c| c.is_ascii_hexdigit() || c == ':' || c == '.');
            (ok.then_some(inside)?, if after.is_empty() { None } else { Some(after.strip_prefix(':')?) })
        }
        None => match authority.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        },
    };
    let host_ok = !host.is_empty() && host.chars().all(|c| c.is_ascii_graphic() && !"/?#@\\[]".contains(c));
    let port_ok = port.is_none_or(|p| (1..=5).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()));
    (host_ok && port_ok).then_some((host, port))
}

/// The person's home folder.
fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from)
}

/// Where `kata` goes in `home`: a folder for a person's own commands.
fn command_at(home: &Path) -> PathBuf {
    home.join(".local/bin/kata")
}

/// What installing the `kata` command did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Installed {
    Installed { path: String },
    Refused { message: String },
}

/// Links `kata` in `home`'s `.local/bin` to `bundled`, the command the app
/// carries, replacing a link already there (the app may have moved);
/// where the link is.
///
/// # Errors
/// In words for the person: the app carries no command, something else
/// is there already, or the folder can't be written.
pub fn install_cli_at(home: &Path, bundled: &Path) -> Result<PathBuf, String> {
    if !bundled.is_file() {
        return Err("This copy of Kata doesn't carry the kata command.".into());
    }
    let link = command_at(home);
    let shown = link.display();
    if link.symlink_metadata().is_ok() && !kata_left(&link) {
        return Err(format!(
            "Something else is already at {shown}; Kata leaves it alone. Remove it to install Kata's."
        ));
    }
    let folder = link.parent().unwrap_or(home);
    std::fs::create_dir_all(folder).map_err(|e| format!("{} can't be made: {e}.", folder.display()))?;
    // Made beside it, then moved over it, so a link already there is
    // never missing.
    // Its name is this attempt's own, so nothing already there is touched.
    let next = link.with_file_name(format!(".kata.next-{}-{}", std::process::id(), unique()));
    link_to(bundled, &next).map_err(|e| format!("{shown} can't be written: {e}."))?;
    std::fs::rename(&next, &link).map_err(|e| {
        let _ = std::fs::remove_file(&next);
        format!("{shown} can't be written: {e}.")
    })?;
    Ok(link)
}

/// Whether `kata` in `home` is a command that runs: a link that leads to a
/// file (not one left behind by an app since moved or deleted).
#[must_use]
pub fn installed_at(home: &Path) -> bool {
    let link = command_at(home);
    is_katas(&link) && link.metadata().is_ok_and(|m| m.is_file())
}

/// Whether `link` is a link into a Kata app: the command inside the app's
/// bundle, so another tool's `kata` (pipx and uv link theirs here too) is
/// never taken for it.
fn is_katas(link: &Path) -> bool {
    is_katas_beside(link, carried().as_deref())
}

/// As [`is_katas`], with `carried` the command this Kata carries: a link
/// to it is Kata's wherever the app is (a build being tried, or Linux).
fn is_katas_beside(link: &Path, carried: Option<&Path>) -> bool {
    std::fs::read_link(link)
        .is_ok_and(|target| target.ends_with("Contents/MacOS/kata") || Some(target.as_path()) == carried)
}

/// The `kata` command this Kata carries, beside its own program.
fn carried() -> Option<PathBuf> {
    std::env::current_exe().ok().and_then(|exe| exe.parent().map(|dir| dir.join("kata")))
}

/// Whether what is at `link` is Kata's to replace: its own link, or a link
/// that leads nowhere any more.
fn kata_left(link: &Path) -> bool {
    let is_link = link.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink());
    // Only a target known to be gone: one this account can't look at may
    // still be another tool's.
    let leads_nowhere = link.metadata().is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
    is_link && (is_katas(link) || leads_nowhere)
}

/// A number no other attempt in this process has used.
fn unique() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

#[cfg(unix)]
fn link_to(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(not(unix))]
fn link_to(_: &Path, _: &Path) -> std::io::Result<()> {
    Err(std::io::Error::other("the kata command is for the Mac"))
}

/// Installs the `kata` command the app carries; see [`install_cli_at`].
///
/// # Errors
/// Only if the worker thread fails; a refusal is an answer.
#[tauri::command]
pub async fn install_cli() -> Result<Installed, CommandError> {
    tauri::async_runtime::spawn_blocking(|| {
        let Some(home) = home() else {
            return Installed::Refused {
                message: "No home folder is set, so there's nowhere to put it.".into(),
            };
        };
        let bundled = carried().unwrap_or_default();
        match install_cli_at(&home, &bundled) {
            Ok(path) => Installed::Installed { path: path.display().to_string() },
            Err(message) => Installed::Refused { message },
        }
    })
    .await
    .map_err(|e| CommandError::Failed { message: e.to_string() })
}

/// Connections for the app: the window's channel always, and the
/// connections kept with the main library in `main` (none without one: the
/// library can't open then), answering while this Kata `holds` it open.
pub fn manage<R: tauri::Runtime>(
    app: &tauri::App<R>,
    shared: &Arc<Shared>,
    main: Option<&Path>,
    holds: bool,
) {
    use tauri::Manager;
    let window = Arc::new(Window::default());
    let handle = app.handle().clone();
    window.bring_forward_with(move || {
        if let Some(main) = handle.get_webview_window("main") {
            // Best effort: a window that can't come forward still shows it.
            #[cfg(desktop)]
            let _ = main.unminimize();
            let _ = main.show();
            let _ = main.set_focus();
        }
    });
    app.manage(Arc::clone(&window));
    let backend = ApiBackend::new(Arc::clone(shared), window);
    let backend = Arc::new(match app.try_state::<Arc<crate::import_session::Imports>>() {
        Some(imports) => backend.with_imports(Arc::clone(&imports)),
        None => backend,
    });
    // Other apps reach Kata on a computer; a phone has no Connections.
    if cfg!(mobile) {
        return;
    }
    if let Some(Ok(connections)) = main.map(|folder| {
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

/// Connections as they stand; `None` where there are none (a phone, or
/// no data folder).
///
/// # Errors
/// Only if the worker thread fails.
#[tauri::command]
pub async fn connections_get<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<Option<ConnectionsView>, CommandError> {
    use tauri::Manager;
    let Some(connections) = app.try_state::<Arc<Connections>>() else { return Ok(None) };
    blocking(&connections, |c| Ok(c.view())).await.map(Some)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_link_to_the_command_this_kata_carries_is_katas_wherever_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let carried = dir.path().join("target/debug/kata");
        let link = dir.path().join("kata");
        std::os::unix::fs::symlink(&carried, &link).unwrap();
        assert!(is_katas_beside(&link, Some(&carried)));
        assert!(!is_katas_beside(&link, Some(&dir.path().join("elsewhere/kata"))));
        assert!(!is_katas_beside(&link, None));
    }
}
