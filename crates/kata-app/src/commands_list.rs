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
    "settle_writes",
    "retry_writes",
    "check_typed",
    "next_due",
    "launched",
    "add_cards",
    "card_for_edit",
    "edit_card",
    "edit_card_later",
    "settle_edit",
    "flush_edit",
    "add_media",
    "set_deck_language",
    "study_card",
    "preview_card",
    "rustfmt",
    "clang_format",
    "keep_clang_format",
];
