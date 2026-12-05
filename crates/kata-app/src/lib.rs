// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Kata app: a Tauri window over the core. It holds no product logic;
//! each command calls `kata-core`.

include!("commands_list.rs");

/// Start the app and run until its window closes.
///
/// # Panics
///
/// If the window can't be made (no display, a broken bundle).
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![])
        .run(tauri::generate_context!())
        .expect("the app runs");
}
