// SPDX-License-Identifier: AGPL-3.0-or-later
//! What other apps reach through Connections: the library Kata has open,
//! read after the window's own writes and written behind them, so a tool's
//! write never lands before an answer given a moment earlier. Each write
//! that lands tells the window, which reads again.

use std::sync::{Arc, Mutex, PoisonError};

use kata_api::{ApiError, Backend, Caller, Request, Response};
use serde::Serialize;
use tauri::ipc::Channel;

use crate::commands::CommandError;
use crate::import_session::Imports;
use crate::state::Shared;

/// What the window hears from other apps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Elsewhere {
    /// The library changed: read it again.
    Changed,
    /// Come forward showing `card`, or Browse searching `query`.
    Browse { query: String, card: Option<String> },
}

/// The window listening, if it is: told through a channel it opened with a
/// command of Kata's own, so the window needs no permission beyond Kata's
/// commands.
#[derive(Default)]
pub struct Window {
    channel: Mutex<Option<Channel<Elsewhere>>>,
    /// A change no window heard (none listening yet, or it had gone), told
    /// to the next that listens so it reads again.
    missed: Mutex<bool>,
    /// Brings the window to the front, once the app has one.
    forward: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
}

impl Window {
    /// Tell `channel` from now on (a page loaded again opens a new one).
    pub fn watch(&self, channel: Channel<Elsewhere>) {
        let mut listening = self.channel.lock().unwrap_or_else(PoisonError::into_inner);
        let mut missed = self.missed.lock().unwrap_or_else(PoisonError::into_inner);
        // Told only once heard: a page gone already leaves it for the next.
        if *missed && channel.send(Elsewhere::Changed).is_ok() {
            *missed = false;
        }
        drop(missed);
        *listening = Some(channel);
    }

    /// How to bring the window to the front when another app asks to show
    /// something in it.
    pub fn bring_forward_with(&self, forward: impl Fn() + Send + Sync + 'static) {
        *self.forward.lock().unwrap_or_else(PoisonError::into_inner) = Some(Box::new(forward));
    }

    /// The library changed by some way other than this window (a sync
    /// round, say): it reads the library again.
    pub fn changed(&self) {
        self.tell(Elsewhere::Changed);
    }

    fn tell(&self, what: Elsewhere) {
        if matches!(what, Elsewhere::Browse { .. })
            && let Some(forward) = &*self.forward.lock().unwrap_or_else(PoisonError::into_inner)
        {
            forward();
        }
        let changed = what == Elsewhere::Changed;
        let listening = self.channel.lock().unwrap_or_else(PoisonError::into_inner);
        let heard = listening.as_ref().is_some_and(|channel| channel.send(what).is_ok());
        if !heard && changed {
            *self.missed.lock().unwrap_or_else(PoisonError::into_inner) = true;
        }
    }
}

pub struct ApiBackend {
    shared: Arc<Shared>,
    window: Arc<Window>,
    /// The Import screen's imports, which an import from here takes turns with.
    imports: Option<Arc<Imports>>,
}

impl ApiBackend {
    #[must_use]
    pub const fn new(shared: Arc<Shared>, window: Arc<Window>) -> Self {
        Self { shared, window, imports: None }
    }

    /// Takes turns writing with `imports`, the screen's.
    #[must_use]
    pub fn with_imports(self, imports: Arc<Imports>) -> Self {
        Self { imports: Some(imports), ..self }
    }
}

impl Backend for ApiBackend {
    fn call(&self, caller: &Caller, request: Request) -> Result<Response, ApiError> {
        if let Request::Browse { query, card } = request {
            self.window.tell(Elsewhere::Browse { query, card });
            return Ok(Response::Done);
        }
        kata_api::for_the_person(caller, &request)?;
        if let Request::Import { path, how } = request {
            // A library that didn't open, or a queue that can't write yet,
            // is refused in the words every other request gets.
            self.shared.write_after_writes(|_| Ok(())).map_err(refused)?;
            // One import writes at a time, the screen's or this one, so a
            // plan never counts as new what another is writing.
            let turn = match &self.imports {
                Some(imports) => {
                    Some(imports.claim().map_err(|e| ApiError::Busy(crate::writes::message(&e)))?)
                }
                None => None,
            };
            // A step at a time, as the Import screen's own, so the window
            // isn't held for the whole import.
            let library = crate::import_commands::AppLibrary(Arc::clone(&self.shared));
            let answer = kata_api::import_with(&library, &path, how.unwrap_or_default());
            // Given back before the window hears, so a plan the screen makes
            // once it reads again counts this import's cards as here.
            drop(turn);
            // Told even when it failed part way: batches before stay written.
            self.window.tell(Elsewhere::Changed);
            return answer;
        }
        let writes = request.writes();
        let run = |lib: &mut kata_core::store::Library| Ok(kata_api::run(lib, caller, request));
        let answered =
            if writes { self.shared.write_after_writes(run) } else { self.shared.after_own_writes(run) };
        let answer = answered.map_err(refused)?;
        if writes && answer.is_ok() {
            self.window.tell(Elsewhere::Changed);
        }
        answer
    }
}

/// What a tool is told when Kata's library didn't open.
pub(crate) const LIBRARY_UNOPENED: &str = "Kata couldn't open its library; its window says why.";

/// Why the library couldn't be reached, for the app asking.
fn refused(e: CommandError) -> ApiError {
    match e {
        CommandError::OpenFailed(_) => ApiError::Failed(LIBRARY_UNOPENED.into()),
        CommandError::Failed { .. } => ApiError::Busy(
            "Kata can't write yet: something written earlier is waiting, or Kata is quitting. Try again in a moment."
                .into(),
        ),
        other => ApiError::Failed(format!("{other:?}")),
    }
}
