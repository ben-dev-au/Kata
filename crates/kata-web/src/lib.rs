// SPDX-License-Identifier: AGPL-3.0-or-later
//! Kata's commands for the browser: the web demo runs the app's own command
//! code (kata-commands) in a worker, over SQLite kept in the browser's
//! private storage (OPFS), or in memory where the browser refuses that
//! storage. Built only for the browser, by scripts/build-demo.sh.
#![cfg(target_arch = "wasm32")]

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::time::Duration;

use kata_commands::demo::{Demo, to_clear};
use kata_core::clock::WallClock;
use kata_core::store::Library;
use rsqlite_vfs::VfsFilesManager;
use serde::Serialize;
use serde_json::{Value, json};
use sqlite_wasm_vfs::sahpool::{OpfsSAHError, OpfsSAHPoolCfg, install};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

/// Where the demo's library lives in the browser's private storage.
const LIBRARY: &str = "/kata-demo.kata";

/// How long after an editor's last change its edit is written, as the app.
const EDIT_DELAY_MS: i32 = 500;

/// The sample decks, made up for the demo, by name.
const SAMPLES: &[(&str, &str)] = &[
    ("Rust", include_str!("../../../app/demo/decks/Rust.md")),
    ("Git", include_str!("../../../app/demo/decks/Git.md")),
    ("Maths", include_str!("../../../app/demo/decks/Maths.md")),
    ("Spanish", include_str!("../../../app/demo/decks/Spanish.md")),
];

/// The time of day, from the browser.
struct BrowserClock;

impl WallClock for BrowserClock {
    #[expect(clippy::cast_possible_truncation, reason = "Date.now() is a whole number of ms, far inside i64")]
    fn now_ms(&self) -> i64 {
        js_sys::Date::now() as i64
    }
}

/// A steady clock for timing renders: the worker's own.
struct RenderTimer;

impl kata_render::RenderClock for RenderTimer {
    fn now(&self) -> Duration {
        let ms = js_sys::global()
            .dyn_into::<web_sys::WorkerGlobalScope>()
            .ok()
            .and_then(|scope| scope.performance())
            .map_or_else(js_sys::Date::now, |p| p.now());
        Duration::from_secs_f64(ms.max(0.0) / 1000.0)
    }
}

thread_local! {
    static OPEN: RefCell<Option<Demo>> = const { RefCell::new(None) };
    /// Counts the edit timers set: only the last one set writes.
    static EDITS: Cell<u64> = const { Cell::new(0) };
}

fn js(e: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&e.to_string())
}

/// What the page is sent: JSON-shaped, as Tauri sends the app's answers.
fn to_page(value: &impl Serialize) -> Result<JsValue, JsValue> {
    value.serialize(&serde_wasm_bindgen::Serializer::json_compatible()).map_err(js)
}

/// Open the demo's library: kept in the browser's private storage when the
/// browser allows it, otherwise in memory. A new library gets the sample
/// decks. Answers `{ kept }`.
///
/// # Errors
/// The library's own, as text.
#[wasm_bindgen]
pub async fn open() -> Result<JsValue, JsValue> {
    OPEN.with(|o| o.borrow_mut().take());
    let kept = install::<sqlite_wasm_rs::WasmOsCallback>(&OpfsSAHPoolCfg::default(), true).await.is_ok();
    let mut lib = if kept {
        Library::open(Path::new(LIBRARY), Box::new(BrowserClock))
    } else {
        Library::open_in_memory(Box::new(BrowserClock))
    }
    .map_err(js)?;
    lib.time_renders(Box::new(RenderTimer));
    let mut demo = Demo::new(lib);
    if demo.is_new().map_err(|e| to_page(&e).unwrap_or_else(|e| e))? {
        add_samples(&mut demo)?;
    }
    OPEN.with(|o| *o.borrow_mut() = Some(demo));
    to_page(&json!({ "kept": kept }))
}

fn add_samples(demo: &mut Demo) -> Result<(), JsValue> {
    let refused = |e: kata_commands::CommandError| to_page(&e).unwrap_or_else(|e| e);
    for (name, markdown) in SAMPLES {
        let source = kata_import::notes::read(markdown, name);
        let deck = demo.call("create_deck", json!({ "name": name })).map_err(refused)?;
        let cards: Vec<Value> = source
            .cards
            .into_iter()
            .map(|c| {
                let kind = match c.kind {
                    kata_import::notes::NoteKind::Basic => "basic",
                    kata_import::notes::NoteKind::Reversed => "reversed",
                    kata_import::notes::NoteKind::Cloze => "cloze",
                };
                json!({ "kind": kind, "front": c.front, "back": c.back, "extra": "", "choices": [], "tags": [] })
            })
            .collect();
        demo.call("add_cards", json!({ "deck": deck, "cards": cards })).map_err(refused)?;
    }
    Ok(())
}

/// Remove the demo's library, so the next `open` starts again on the
/// sample decks. The library is closed first, so nothing of it is held.
/// The storage is cleared whatever the last open came to, so a kept
/// library that can't be opened is cleared too.
///
/// # Errors
/// The storage's own, as text, including storage there but out of reach
/// (held by another worker): the page then says the start again failed.
/// A browser with no private storage, or one that refuses it, has
/// nothing to clear.
#[wasm_bindgen]
pub async fn reset() -> Result<(), JsValue> {
    OPEN.with(|o| o.borrow_mut().take());
    let found = install::<sqlite_wasm_rs::WasmOsCallback>(&OpfsSAHPoolCfg::default(), true).await;
    if let Some(pool) = to_clear(found, storage_refused).map_err(js)? {
        pool.clear().map_err(js)?;
    }
    Ok(())
}

/// Whether the browser has no private storage for the demo, or refused
/// its root (site data blocked, a private window): there is nothing kept
/// to clear. Told by which step failed, not the error's name, since
/// Safari's engine refuses with its generic one. Any later failure, once
/// the storage was reached (the demo's own folder, or storage held by
/// another worker), is not this.
fn storage_refused(e: &OpfsSAHError) -> bool {
    matches!(e, OpfsSAHError::NotSupported | OpfsSAHError::Opfs { operation: "get OPFS root", .. })
}

/// Run one command as the app would: its answer, or the app's own error
/// JSON. An editor's edit left waiting is written half a second after its
/// editor's last change, unless a command writes it sooner.
///
/// # Errors
/// The command's `CommandError`, as the JSON the app gives.
#[wasm_bindgen]
pub fn call(command: &str, args: JsValue) -> Result<JsValue, JsValue> {
    let args: Value = if args.is_undefined() || args.is_null() {
        Value::Object(serde_json::Map::new())
    } else {
        serde_wasm_bindgen::from_value(args).map_err(js)?
    };
    let (answer, waiting) = OPEN.with(|o| {
        let mut open = o.borrow_mut();
        let demo = open.as_mut().ok_or_else(|| js("the demo's library isn't open"))?;
        Ok::<_, JsValue>((demo.call(command, args), demo.has_waiting()))
    })?;
    if waiting && command == "edit_card_later" {
        write_edits_later()?;
    }
    match answer {
        Ok(answer) => to_page(&answer),
        Err(e) => Err(to_page(&e)?),
    }
}

/// Set a timer to write the waiting edits; one set since replaces it.
fn write_edits_later() -> Result<(), JsValue> {
    let mine = EDITS.with(|n| {
        n.set(n.get() + 1);
        n.get()
    });
    let write = Closure::once_into_js(move || {
        if EDITS.with(Cell::get) == mine {
            // A failed write still waits, for the next command that writes
            // it, or its editor's settle.
            OPEN.with(|o| o.borrow_mut().as_mut().map(Demo::write_waiting));
        }
    });
    let scope: web_sys::WorkerGlobalScope = js_sys::global().dyn_into()?;
    scope.set_timeout_with_callback_and_timeout_and_arguments_0(write.unchecked_ref(), EDIT_DELAY_MS)?;
    Ok(())
}
