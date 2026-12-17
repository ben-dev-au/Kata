// SPDX-License-Identifier: AGPL-3.0-or-later
//! AnkiConnect's envelope: `{action, version, params, key}` in, and out
//! the bare result for version 4 and below (or none given), or exactly
//! `{result, error}` for 5 and 6; a failure always comes as the latter.
//! `multi`'s children each follow their own version and key.

use serde_json::{Value, json};

use super::Door;
use super::actions;
use crate::backend::{Backend, Caller};
use crate::request::{ApiError, Request, Response};

/// Actions in one request, those inside `multi` counted, never `multi`
/// itself.
const MOST_ACTIONS: usize = 10_000;
/// `multi` inside `multi`, at most this deep.
const MOST_DEPTH: usize = 4;

/// What every action in a request shares.
pub(super) struct Ctx<'a> {
    pub(super) door: &'a Door,
    backend: &'a dyn Backend,
    pub(super) caller: Caller,
    pub(super) listed: bool,
    key: &'a str,
    /// Whether this action may have Kata read a file by its path: not for
    /// a web page that skipped the key by being listed, as a page can't
    /// read the disk itself.
    pub(super) reads_paths: bool,
}

impl Ctx<'_> {
    /// `request` answered, a refusal as its words.
    pub(super) fn call(&self, request: Request) -> Result<Response, String> {
        self.backend.call(&self.caller, request).map_err(|e: ApiError| e.to_string())
    }

    /// The reply to one action as its version wants it.
    pub(super) fn one(&self, request: &Value) -> Value {
        let action = request.get("action").and_then(Value::as_str).unwrap_or_default();
        let version = request.get("version").and_then(Value::as_i64).unwrap_or(4);
        let empty = json!({});
        let params = request.get("params").filter(|p| !p.is_null()).unwrap_or(&empty);
        let sent = request.get("key").and_then(Value::as_str).unwrap_or_default();
        let keyed = crate::server::same_key(sent, self.key);
        let result = if action != "requestPermission" && !self.listed && !keyed {
            Err("valid api key must be provided".to_owned())
        } else {
            // A scheme is the same in any case: `HTTP://` is a web page's.
            let web_page = matches!(&self.caller, Caller::Tool { origin: Some(o) }
                if o.get(..7).is_some_and(|s| s.eq_ignore_ascii_case("http://"))
                    || o.get(..8).is_some_and(|s| s.eq_ignore_ascii_case("https://")));
            let this = Ctx { caller: self.caller.clone(), reads_paths: keyed || !web_page, ..*self };
            actions::run(&this, action, params)
        };
        reply(version, result)
    }
}

fn reply(version: i64, result: Result<Value, String>) -> Value {
    match result {
        Ok(value) if version <= 4 => value,
        Ok(value) => json!({ "result": value, "error": null }),
        Err(error) => json!({ "result": null, "error": error }),
    }
}

/// How many actions `request` holds, `multi`s and all, refusing past the
/// limits before any is run.
fn count(request: &Value, depth: usize, total: &mut usize) -> Result<(), String> {
    if request.get("action").and_then(Value::as_str) == Some("multi") {
        if depth >= MOST_DEPTH {
            return Err(format!("`multi` goes at most {MOST_DEPTH} deep; send the rest in another request."));
        }
        let actions = request.pointer("/params/actions").and_then(Value::as_array);
        for action in actions.into_iter().flatten() {
            count(action, depth + 1, total)?;
        }
    } else {
        *total += 1;
        if *total > MOST_ACTIONS {
            return Err("At most 10,000 actions in one request; send the rest in another.".into());
        }
    }
    Ok(())
}

pub(super) fn answer(
    door: &Door,
    body: &[u8],
    origin: Option<&str>,
    listed: bool,
    key: &str,
    backend: &dyn Backend,
) -> Value {
    if body.iter().all(u8::is_ascii_whitespace) {
        return json!({ "apiVersion": "AnkiConnect v.6" });
    }
    let request: Value = match serde_json::from_slice(body) {
        Ok(request) => request,
        Err(e) => return reply(6, Err(format!("The request isn't JSON: {e}."))),
    };
    let version = request.get("version").and_then(Value::as_i64).unwrap_or(4);
    if let Err(refused) = count(&request, 0, &mut 0) {
        return reply(version, Err(refused));
    }
    let caller = Caller::Tool { origin: origin.map(str::to_owned) };
    Ctx { door, backend, caller, listed, key, reads_paths: false }.one(&request)
}
