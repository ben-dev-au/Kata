// SPDX-License-Identifier: AGPL-3.0-or-later
// Shared by build.rs and the crate, so the permissions generated for the
// webview always match the commands registered.

/// Every command the webview may call. Nothing else is exposed.
pub const COMMANDS: &[&str] = &[
    "app_info",
    "decks",
    "collections",
    "browse",
    "browse_at",
    "card",
    "create_deck",
    "create_collection",
    "rename_deck",
    "move_deck",
    "study",
    "review",
    "retract",
    "check_typed",
    "next_due",
    "launched",
];
