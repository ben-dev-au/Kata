// SPDX-License-Identifier: AGPL-3.0-or-later
//! The import plan: what a file becomes before anything is written. Where
//! each card goes, what each note type and field becomes, which answers
//! come with each card, what can't be kept, and what importing a file
//! again changes. Building a plan never writes; it's built again when a
//! choice changes.

mod anki;
mod classify;
mod text;

use std::collections::BTreeMap;

use kata_core::ids::CardId;
use kata_core::model::CardKind;
use kata_core::store::{ImportCard, ImportCollection};

pub use anki::build;
pub use text::{build_notes, build_text, row_prefix};

use crate::convert::Changes;
use crate::package::SourceKind;

/// How a file that matches cards already here comes in (decision 85).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Again {
    /// New cards are added; cards the file changed take its changes, unless
    /// edited here since, which keep the edit and are listed.
    #[default]
    Update,
    /// New cards are added; every matched card takes the file's version,
    /// edits here included, which are listed.
    Replace,
    /// New cards are added; every matched card is made again from the file,
    /// changed or not, unless edited here since: it mends cards an older
    /// Kata read badly.
    ReadAgain,
    /// Only new cards are added; matched cards are left as they are.
    AddNewOnly,
}

/// Where a source field goes on a Kata card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    Front,
    Back,
    Extra,
    /// Left out, and counted.
    Out,
}

/// What a source note type becomes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TypeKind {
    Card(CardKind),
    /// Kata has no such card yet: its notes are skipped and listed (decision 91).
    ImageOcclusion,
}

/// Why notes or rows were left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SkipWhy {
    /// Image occlusion notes (decision 91).
    ImageOcclusion,
    /// A note over the reader's field limit.
    TooLarge,
    /// A note with no cards, or a type the file doesn't hold.
    NoCards,
    /// A source id that's empty or over 200 bytes, which nothing could match by.
    BadId,
    EmptyFront,
    EmptyBack,
    /// A cloze note with no cloze in it.
    NoCloze,
    /// The same note or row twice in one file.
    Repeat,
    /// A row a card here came from already.
    AlreadyHere,
    /// A row whose card was deleted here: it stays deleted.
    DeletedHere,
}

/// Why a media file isn't kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Why {
    Sound,
    /// Not an image Kata keeps (SVG, video and the like).
    NotAnImage,
    /// Over 20 MB.
    TooLarge,
    /// A card shows it but the file doesn't hold it.
    Missing,
}

/// The kinds of change a few cards are shown for, as examples.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Example {
    Code,
    Maths,
    Colour,
    KeptHtml,
    Sound,
    Removed,
    MissingImage,
    ReadAsText,
    Custom,
    Styled,
    PartlySuspended,
}

/// At most this many example cards for each kind of change.
pub const EXAMPLES: usize = 6;

/// A deck the import makes or adds to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedDeck {
    /// Top first, inside the import's collection.
    pub path: Vec<String>,
    /// The path joined with ` › `.
    pub name: String,
    pub cards: u32,
    /// Prompts due by the import, as Kata works their schedules out.
    pub due: u32,
}

/// A source note type and what it becomes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedType {
    pub name: String,
    pub kind: TypeKind,
    /// One of the source's own types, unchanged.
    pub stock: bool,
    /// Custom styling whose layout can't be kept.
    pub styled: bool,
    /// Its fields are read as the Markdown they hold.
    pub markdown: bool,
    pub notes: u32,
    pub fields: Vec<(String, Side)>,
}

/// The progress the new cards bring, by source card (Kata's prompt).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub new: u32,
    pub review: u32,
    /// Learning or relearning.
    pub learning: u32,
    /// Kata cards all of whose source cards are suspended.
    pub suspended: u32,
    /// Kata cards some of whose source cards are suspended: listed.
    pub partly_suspended: u32,
    /// Prompts due a day or more before the import.
    pub overdue: u32,
    /// Answers coming in, on every card written.
    pub answers: u32,
}

/// The file's media.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MediaPlan {
    /// Images the cards show, to be stored.
    pub images: u32,
    pub sounds: u32,
    /// The images' sizes, as the file states them.
    pub kept_bytes: u64,
    pub not_kept: Vec<(String, Why)>,
    /// The package entry each kept image is read from, by name.
    pub entries: BTreeMap<String, String>,
}

/// What importing a file again does, when it matches cards here.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct AgainCounts {
    /// Matched cards the file hasn't changed.
    pub same: u32,
    /// Matched cards the file has a newer version of.
    pub changed: u32,
    /// Matched cards [`Again::ReadAgain`] makes again from the file.
    pub to_read: u32,
    /// Cards new to the library.
    pub added: u32,
    /// Answers the file gained since the matched cards last took its answers.
    pub new_answers: u32,
    /// Cards edited here since they last took the file's version: kept under
    /// Update and Read again, replaced under Replace, listed every way.
    pub edited_in_kata: Vec<CardId>,
    /// Matched cards deleted here: never written.
    pub deleted_in_kata: u32,
}

/// One card to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedCard {
    pub card: ImportCard,
    /// The file's images its fields link, by name, to store and relink.
    pub images: Vec<String>,
    /// Images written into its fields, linked as `inline:<n>`.
    pub inline: Vec<Vec<u8>>,
}

/// Everything the plan screen shows, and the cards to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportPlan {
    /// The app it came from, as the screen names it.
    pub source: String,
    pub collection: ImportCollection,
    pub decks: Vec<PlannedDeck>,
    pub types: Vec<PlannedType>,
    /// What converting the fields changed, over every card written.
    pub content: Changes,
    /// Up to [`EXAMPLES`] cards (places in `cards`) for each kind of change.
    pub examples: BTreeMap<Example, Vec<usize>>,
    pub progress: Progress,
    pub media: MediaPlan,
    /// Present only when the file matches cards already here.
    pub again: Option<AgainCounts>,
    pub skipped: Vec<(SkipWhy, u32)>,
    pub cards: Vec<PlannedCard>,
}

/// The start of every source id from this kind of file.
#[must_use]
pub const fn source_prefix(kind: SourceKind) -> &'static str {
    match kind {
        SourceKind::Anki => "anki:",
        SourceKind::Mochi => "mochi:",
    }
}

/// Counts of skipped notes or rows, by why.
#[derive(Default)]
struct Skips(BTreeMap<SkipWhy, u32>);

impl Skips {
    fn add(&mut self, why: SkipWhy, n: u32) {
        if n > 0 {
            *self.0.entry(why).or_insert(0) += n;
        }
    }

    fn into_vec(self) -> Vec<(SkipWhy, u32)> {
        self.0.into_iter().collect()
    }
}

/// Records card `at` as an example of `kind`, while there's room.
fn example(examples: &mut BTreeMap<Example, Vec<usize>>, kind: Example, at: usize) {
    let list = examples.entry(kind).or_default();
    if list.len() < EXAMPLES {
        list.push(at);
    }
}

/// The examples a card's changes make it.
fn examples_of(changes: &Changes) -> impl Iterator<Item = Example> {
    [
        (changes.code_blocks, Example::Code),
        (changes.maths, Example::Maths),
        (changes.colour, Example::Colour),
        (changes.kept_html, Example::KeptHtml),
        (changes.sounds, Example::Sound),
        (changes.removed, Example::Removed),
        (u32::from(!changes.missing.is_empty()), Example::MissingImage),
        (changes.read_as_text, Example::ReadAsText),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .map(|(_, kind)| kind)
}

/// Each name once, in order.
fn dedupe(names: &mut Vec<String>) {
    names.sort_unstable();
    names.dedup();
}

/// A deck path as the screen shows it.
fn deck_name(path: &[String]) -> String {
    path.join(" › ")
}
