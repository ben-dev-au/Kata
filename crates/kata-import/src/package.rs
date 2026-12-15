// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a source file holds, in the shape the prototype reads it: notes,
//! the cards made from them, their answers, decks by path and media by name.

use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    Anki,
    Mochi,
}

/// Everything read from one file.
#[derive(Debug, Clone)]
pub struct Package {
    pub source: SourceKind,
    /// The file's name without its extension.
    pub name: String,
    /// Each deck's path, top first.
    pub decks: BTreeMap<i64, Vec<String>>,
    pub types: BTreeMap<i64, NoteType>,
    pub notes: Vec<Note>,
    pub cards: Vec<SourceCard>,
    /// Graded answers only (1 to 4); manual reschedules are left out.
    pub reviews: Vec<SourceReview>,
    /// Media by the name notes use for it.
    pub media: BTreeMap<String, MediaEntry>,
    /// Notes too large to read, listed for the summary.
    pub skipped: Vec<SkippedNote>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteType {
    pub name: String,
    pub fields: Vec<String>,
    pub templates: Vec<Template>,
    pub css: String,
    pub cloze: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Template {
    pub name: String,
    pub front: String,
    pub back: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub id: i64,
    pub guid: String,
    /// The note type's id.
    pub mid: i64,
    pub modified_s: i64,
    pub fields: Vec<String>,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceState {
    New,
    Learning,
    Review,
    Relearning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceCard {
    pub id: i64,
    pub note: i64,
    pub deck: i64,
    /// Which of the note type's templates made it.
    pub ord: u32,
    pub state: SourceState,
    pub suspended: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceReview {
    pub card: i64,
    pub at_ms: i64,
    /// 1 to 4: Again, Hard, Good, Easy.
    pub grade: u8,
    pub duration_ms: u32,
    /// Anki's kind of answer: 0 learning, 1 review, 2 relearning, 3 filtered.
    pub kind: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaEntry {
    /// The package's numbered entry that holds the file.
    pub entry: String,
    /// The size the package states; a guide only.
    pub size: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkippedNote {
    pub id: i64,
    pub bytes: u64,
}

/// An opened package, for reading its media after the plan is confirmed.
pub struct PackageFiles {
    pub(crate) zip: zip::ZipArchive<std::fs::File>,
    pub(crate) limits: crate::Limits,
    pub(crate) package_len: u64,
    /// Bytes unpacked so far, held to `limits.unpacked_bytes`.
    pub(crate) unpacked: u64,
    /// Whether media is read by its entry's name (Mochi's attachments)
    /// rather than only by number (Anki's).
    pub(crate) by_name: bool,
}
