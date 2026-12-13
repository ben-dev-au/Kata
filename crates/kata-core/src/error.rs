// SPDX-License-Identifier: AGPL-3.0-or-later
//! Errors returned by the core.

/// Everything that can go wrong in the core.
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("could not read or write event data: {0}")]
    Json(#[from] serde_json::Error),
    #[error("scheduler error: {0}")]
    Scheduler(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("no time zone is named {0:?}")]
    UnknownZone(String),
    #[error("could not read or write a file: {0}")]
    Io(#[from] std::io::Error),
    #[error(
        "this library was written by a newer Kata (schema {found}; this version reads up to {supported})"
    )]
    NewerSchema { found: u32, supported: u32 },
    #[error("a field can hold at most {limit} bytes")]
    FieldTooLarge { limit: usize },
    #[error("a change can hold at most {limit} bytes")]
    ChangeTooLarge { limit: usize },
    #[error("a change can hold at most {limit} values (tags, choices and the like)")]
    TooManyValues { limit: usize },
    #[error("that list position is not one a page gave")]
    BadCursor,
}

/// Result type used throughout the core.
pub type Result<T> = std::result::Result<T, CoreError>;
