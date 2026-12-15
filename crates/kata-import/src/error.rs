// SPDX-License-Identifier: AGPL-3.0-or-later
//! Why a file couldn't be read, in words for the person importing it.

/// A file Kata won't import, or an import that couldn't finish. Reading a
/// file or planning it writes nothing; an error while applying a plan
/// leaves the whole batches written before it.
#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("This file isn't an Anki package.")]
    NotAPackage,
    /// `what` finishes the sentence: "too many notes".
    #[error("This file is bigger than Kata can import ({what}).")]
    TooLarge { what: &'static str },
    #[error("This file is damaged and can't be read ({0}).")]
    Damaged(String),
    #[error("{0}")]
    Unsupported(String),
    #[error("Kata couldn't read or write a file while importing: {0}")]
    Io(#[from] std::io::Error),
    /// The library refused a write; batches written before it stay.
    #[error("Kata couldn't write the import ({0}).")]
    Library(String),
}

/// A query stopped by the time limit is too large; any other failure is damage.
impl From<rusqlite::Error> for ImportError {
    fn from(e: rusqlite::Error) -> ImportError {
        match e.sqlite_error_code() {
            Some(rusqlite::ErrorCode::OperationInterrupted) => {
                ImportError::TooLarge { what: "too slow to read" }
            }
            _ => ImportError::Damaged(e.to_string()),
        }
    }
}
