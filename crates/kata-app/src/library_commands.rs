// SPDX-License-Identifier: AGPL-3.0-or-later
//! The page's Sync and backups commands for the open library: rewind (its
//! points, a preview, the rewind itself with progress, and the rewinds
//! done), images no card uses, and export. The export's file is picked in
//! the system's own save panel, never by the page, and no path goes back.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use serde::Serialize;
use tauri::Runtime;

use crate::commands::{self, CommandError};
use crate::state::Shared;
use crate::{Timing, after_own_writes, after_writes};

/// How far the rewind under way has got, for the page to ask.
#[derive(Default)]
pub struct RewindProgress {
    running: AtomicBool,
    done: AtomicU32,
    total: AtomicU32,
}

/// A rewind's progress, as the page is told it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Progress {
    pub done: u32,
    pub total: u32,
}

impl RewindProgress {
    fn set(&self, done: u32, total: u32) {
        self.done.store(done, Ordering::Relaxed);
        self.total.store(total, Ordering::Relaxed);
    }

    /// The rewind under way's progress, or `None` with none running.
    #[must_use]
    pub fn now(&self) -> Option<Progress> {
        self.running.load(Ordering::Acquire).then(|| Progress {
            done: self.done.load(Ordering::Relaxed),
            total: self.total.load(Ordering::Relaxed),
        })
    }
}

#[tauri::command]
pub async fn rewind_points(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
) -> Result<Vec<commands::RewindPointView>, CommandError> {
    after_own_writes(shared, timing, |lib| Ok(lib.rewind_points()?.into_iter().map(Into::into).collect()))
        .await
}

#[tauri::command]
pub async fn rewind_preview(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    point: String,
) -> Result<commands::RewindPreviewView, CommandError> {
    after_own_writes(shared, timing, move |lib| Ok(lib.rewind_preview(&point)?.into())).await
}

/// Rewinds to `point`, once the writes queued before it are written.
#[tauri::command]
pub async fn rewind(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    progress: tauri::State<'_, Arc<RewindProgress>>,
    point: String,
) -> Result<commands::RewindReportView, CommandError> {
    let progress = Arc::clone(&progress);
    if progress.running.swap(true, Ordering::AcqRel) {
        return Err(CommandError::Failed { message: "a rewind is already under way".into() });
    }
    progress.set(0, 0);
    let told = Arc::clone(&progress);
    let report = after_writes(shared, timing, move |lib| {
        Ok(lib.rewind(&point, &|done, total| told.set(done, total))?.into())
    })
    .await;
    progress.running.store(false, Ordering::Release);
    report
}

#[tauri::command]
pub async fn rewind_progress(
    progress: tauri::State<'_, Arc<RewindProgress>>,
) -> Result<Option<Progress>, CommandError> {
    Ok(progress.now())
}

/// The rewinds done, newest first, on any device.
#[tauri::command]
pub async fn rewinds(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
) -> Result<Vec<commands::RewindView>, CommandError> {
    after_own_writes(shared, timing, |lib| commands::rewinds(lib)).await
}

#[tauri::command]
pub async fn unused_media(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
) -> Result<commands::Unused, CommandError> {
    after_own_writes(shared, timing, |lib| commands::unused(lib)).await
}

/// Removes the images no card uses from this device; the folder lets them
/// go once no device has used them for 30 days. Returns the bytes freed.
#[tauri::command]
pub async fn remove_unused(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
) -> Result<u64, CommandError> {
    after_writes(shared, timing, commands::remove_unused).await
}

/// Exports the library to a file picked in the save panel. Returns the
/// file's name, or `None` if the panel was cancelled.
#[tauri::command]
pub async fn export_library<R: Runtime>(
    app: tauri::AppHandle<R>,
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
) -> Result<Option<String>, CommandError> {
    let picked = tauri::async_runtime::spawn_blocking(move || pick_export(&app))
        .await
        .map_err(|e| CommandError::Failed { message: format!("the save panel closed part way: {e}") })?;
    let Some(path) = picked else { return Ok(None) };
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
    after_own_writes(shared, timing, move |lib| commands::export_to(lib, &path)).await?;
    Ok(name)
}

#[cfg(target_os = "macos")]
fn pick_export<R: Runtime>(app: &tauri::AppHandle<R>) -> Option<PathBuf> {
    let (send, receive) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let _ = send.send(macos::save());
    })
    .ok()?;
    receive.recv().ok().flatten()
}

#[cfg(not(target_os = "macos"))]
fn pick_export<R: Runtime>(_app: &tauri::AppHandle<R>) -> Option<PathBuf> {
    None
}

#[cfg(target_os = "macos")]
mod macos {
    use std::path::PathBuf;

    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSModalResponseOK, NSSavePanel};
    use objc2_foundation::NSString;

    pub fn save() -> Option<PathBuf> {
        let mtm = MainThreadMarker::new()?;
        let panel = NSSavePanel::savePanel(mtm);
        panel.setCanCreateDirectories(true);
        panel.setNameFieldStringValue(&NSString::from_str("Kata export.jsonl"));
        panel.setMessage(Some(&NSString::from_str(
            "Every card, deck and answer in one file. Kata, or any program, can read it back.",
        )));
        panel.setPrompt(Some(&NSString::from_str("Export")));
        if panel.runModal() != NSModalResponseOK {
            return None;
        }
        panel.URL()?.path().map(|p| PathBuf::from(p.to_string()))
    }
}
