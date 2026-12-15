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
use crate::state::Shared;

/// What the window hears from other apps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Elsewhere {
    /// The library changed: read it again.
    Changed,
    /// Open Browse with `query`.
    Browse { query: String },
}

/// The window listening, if it is: told through a channel it opened with a
/// command of Kata's own, so the window needs no permission beyond Kata's
/// commands.
#[derive(Default)]
pub struct Window(Mutex<Option<Channel<Elsewhere>>>);

impl Window {
    /// Tell `channel` from now on (a page loaded again opens a new one).
    pub fn watch(&self, channel: Channel<Elsewhere>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(channel);
    }

    fn tell(&self, what: Elsewhere) {
        if let Some(channel) = &*self.0.lock().unwrap_or_else(PoisonError::into_inner) {
            // A window gone (closing) has nothing to read again.
            drop(channel.send(what));
        }
    }
}

pub struct ApiBackend {
    shared: Arc<Shared>,
    window: Arc<Window>,
}

impl ApiBackend {
    #[must_use]
    pub const fn new(shared: Arc<Shared>, window: Arc<Window>) -> Self {
        Self { shared, window }
    }
}

impl Backend for ApiBackend {
    fn call(&self, caller: &Caller, request: Request) -> Result<Response, ApiError> {
        if let Request::Browse { query } = request {
            self.window.tell(Elsewhere::Browse { query });
            return Ok(Response::Done);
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

/// Why the library couldn't be reached, for the app asking.
fn refused(e: CommandError) -> ApiError {
    match e {
        CommandError::OpenFailed(_) => {
            ApiError::Failed("Kata couldn't open its library; its window says why.".into())
        }
        CommandError::Failed { .. } => ApiError::Busy(
            "Kata can't write yet: something written earlier is waiting, or Kata is quitting. Try again in a moment."
                .into(),
        ),
        other => ApiError::Failed(format!("{other:?}")),
    }
}
