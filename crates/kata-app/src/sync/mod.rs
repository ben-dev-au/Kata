// SPDX-License-Identifier: AGPL-3.0-or-later
//! Sync in the app: a background service that runs `kata-sync`'s rounds
//! through its own handle on the library, so study never waits on it.

pub mod schedule;
