// SPDX-License-Identifier: AGPL-3.0-or-later
//! Asking the app to quit: closing its window, or the app menu's Quit
//! (Cmd+Q), which is Kata's own item so it goes through the same hold
//! (`quitting`). The Dock's Quit, logging out and scripted quits end the
//! app without asking; what is left is kept then (`Shared::leave`).

use std::sync::Arc;

#[cfg(desktop)]
use tauri::menu::MenuEvent;
#[cfg(target_os = "macos")]
use tauri::menu::{Menu, MenuItem, MenuItemKind};
use tauri::{AppHandle, Manager, Runtime, Window, WindowEvent};

use crate::quitting::QuitStep;
use crate::state::Shared;

/// The id of the app menu's own Quit.
pub const QUIT_ITEM: &str = "kata-quit";

/// The app menu's own Quit's keys: the standard Quit's.
pub const QUIT_KEYS: &str = "CmdOrCtrl+Q";

/// The standard app menu, its Quit replaced by Kata's own item with the
/// same words, in the same place, on the same keys (Cmd+Q).
///
/// # Errors
/// When a menu can't be made.
#[cfg(target_os = "macos")]
pub fn menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let menu = Menu::default(app)?;
    if let Some(MenuItemKind::Submenu(app_menu)) = menu.items()?.into_iter().next() {
        let items = app_menu.items()?;
        let standard_quit = items.iter().rposition(|item| {
            matches!(item, MenuItemKind::Predefined(p) if p.text().is_ok_and(|t| t.starts_with("Quit")))
        });
        if let Some(at) = standard_quit {
            let label = match &items[at] {
                MenuItemKind::Predefined(p) => p.text()?,
                _ => unreachable!("found above"),
            };
            app_menu.remove_at(at)?;
            app_menu.insert(&MenuItem::with_id(app, QUIT_ITEM, label, true, Some(QUIT_KEYS))?, at)?;
        }
    }
    Ok(menu)
}

/// Ask to quit: the app goes once everything is written, or the quit is
/// held for the page to answer.
fn request<R: Runtime>(shared: &Arc<Shared>, app: &AppHandle<R>) {
    if shared.may_quit() {
        app.exit(0);
        return;
    }
    let app = app.clone();
    let shared = Arc::clone(shared);
    std::thread::spawn(move || {
        if shared.ask_to_quit() == QuitStep::Go {
            app.exit(0);
        }
    });
}

/// Closing the window while writes are queued: the close waits while they
/// are written, held if one fails.
pub(crate) fn on_window_event<R: Runtime>(shared: &Arc<Shared>, window: &Window<R>, event: &WindowEvent) {
    if let WindowEvent::CloseRequested { api, .. } = event
        && !shared.may_quit()
    {
        api.prevent_close();
        request(shared, window.app_handle());
    }
}

/// The app menu's Quit: as closing the window. Phones have no menu.
#[cfg(desktop)]
pub fn on_menu_event<R: Runtime>(shared: &Arc<Shared>, app: &AppHandle<R>, event: &MenuEvent) {
    if event.id() == QUIT_ITEM {
        request(shared, app);
    }
}
