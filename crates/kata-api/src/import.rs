// SPDX-License-Identifier: AGPL-3.0-or-later
//! Importing a file someone names, as the Import screen does with its
//! choices left as they are: a sheet's columns guessed, every card basic.

use std::cell::RefCell;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use kata_core::model::CardKind;
use kata_core::store::Library;
use kata_import::apply::{self, LibraryAccess};
use kata_import::file::{self, Format, NOT_A_FORMAT, Source};
use kata_import::plan::{self, Again, Choices};
use kata_import::{Limits, PackageFiles, text};

use crate::request::{ApiError, ImportHow, ImportedView, Response};

/// The library, held for one import.
struct Held<'a>(RefCell<&'a mut Library>);

impl LibraryAccess for Held<'_> {
    fn with<T>(&self, f: impl FnOnce(&mut Library) -> kata_core::Result<T>) -> kata_core::Result<T> {
        f(&mut self.0.borrow_mut())
    }
}

fn unreadable(e: &kata_import::ImportError) -> ApiError {
    ApiError::BadInput(e.to_string())
}

/// Imports the file at `path` into the library Kata holds.
///
/// # Errors
/// As `import_with`.
pub(crate) fn import(lib: &mut Library, path: &Path, how: ImportHow) -> Result<Response, ApiError> {
    import_with(&Held(RefCell::new(lib)), path, how)
}

/// Imports the file at `path`, taking the library only for each step that
/// reads or writes it: reading and unpacking the file happen outside, so
/// an open Kata's window waits for one batch at a time, never the whole
/// import.
///
/// # Errors
/// `BadInput` for a file Kata can't read, in the reader's words; `Failed`
/// when the library can't be written (batches written before stay).
pub fn import_with<L: LibraryAccess>(access: &L, path: &Path, how: ImportHow) -> Result<Response, ApiError> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let format = Format::of(name).ok_or_else(|| ApiError::BadInput(NOT_A_FORMAT.into()))?;
    // A pipe or a device would hold the request open waiting for bytes.
    let what = std::fs::metadata(path)
        .map_err(|e| ApiError::BadInput(format!("Kata can't read that file: {e}.")))?;
    if !what.is_file() {
        return Err(ApiError::BadInput("Kata can't import that: it isn't a file.".into()));
    }
    let scratch =
        tempfile::tempdir().map_err(|e| ApiError::Failed(format!("No folder to unpack into: {e}")))?;
    let limits = Limits::DEFAULT;
    let source = file::read(path, name, format, &limits, scratch.path()).map_err(|e| unreadable(&e))?;
    let again = match how {
        ImportHow::Update => Again::Update,
        ImportHow::Replace => Again::Replace,
        ImportHow::ReadAgain => Again::ReadAgain,
        ImportHow::AddNewOnly => Again::AddNewOnly,
    };
    let taken = access.with(|lib| lib.loose_decks_in_use())?;
    let choices = Choices { taken, ..Choices::from(again) };
    let plan = match &source {
        Source::Package(package) => {
            let prefix = plan::source_prefix(package.source);
            let (known, now) = access.with(|lib| Ok((lib.sources(prefix)?, lib.now_ms())))?;
            plan::build(package, &known, choices, now)
        }
        Source::Text(source) => {
            let roles = text::guess_roles(&source.rows, source.header);
            plan::build_text(
                source,
                &roles,
                CardKind::Basic,
                &file::known_rows(access, &source.name)?,
                choices,
            )
        }
        Source::Notes(source) => plan::build_notes(source, &file::known_rows(access, &source.name)?, choices),
    };
    let mut files = match format {
        Format::Anki => Some(PackageFiles::open(path, &limits).map_err(|e| unreadable(&e))?),
        Format::Mochi => Some(PackageFiles::open_attachments(path, &limits).map_err(|e| unreadable(&e))?),
        Format::Text | Format::Excel | Format::Notes => None,
    };
    let done = apply::apply(&plan, files.as_mut(), access, &|_| {}, &AtomicBool::new(false))
        .map_err(|e| match e {
            kata_import::ImportError::Io(io) if io.kind() == std::io::ErrorKind::ResourceBusy => ApiError::Busy(
                "Kata is busy writing something else; try again in a moment. Cards already imported stay, and importing the file again brings in the rest."
                    .into(),
            ),
            e => ApiError::Failed(e.to_string()),
        })?;
    Ok(Response::Imported(ImportedView {
        added: done.added,
        updated: done.updated,
        answers: done.answers,
        skipped: done.skipped.iter().map(|(_, n)| n).sum(),
        media_not_kept: u32::try_from(done.not_kept.len()).unwrap_or(u32::MAX),
    }))
}
