// SPDX-License-Identifier: AGPL-3.0-or-later
//! The import plan: what a file becomes before anything is written. Where
//! each card goes, what each note type and field becomes, which answers
//! come with each card, what can't be kept, and what importing a file
//! again changes. Building a plan never writes; it's built again when a
//! choice changes.

mod anki;
mod check;
mod choices;
mod classify;
mod place;
mod places;
mod settle;
mod shape;
mod table;
mod text;

use std::collections::BTreeMap;

use kata_core::ids::CardId;
use kata_core::model::CardKind;
use kata_core::store::{ImportCard, ImportCollection};

pub use anki::{
    FIELD_CHARS, FieldText, Index, Preview, build, build_with, in_file, note_fields, note_sides, notes_held,
    preview,
};
pub use check::{Alone, Check, Fill, Held, Settle, Stands, Together, With};
pub use choices::{Choices, RowChoice, TagChoice, TextAs, TypeChoice};
pub(crate) use classify::{on_front, plainly_on_front};
pub use settle::Settling;
pub use table::{
    Added, AskingCard, CardState, Cell, CheckGroup, DeckRow, ROW_TAGS, RowAsks, RowTag, RowType, Table,
    TableCard, Tick, Waiting,
};
pub use text::{build_notes, build_text, preview_notes, preview_text, row_prefix};

use crate::convert::{Changes, occlusion, strip_tags};
use crate::package::{Note, SourceKind};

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
    /// The picture of a picture card, or the boxes over it: not a choice.
    Picture,
    /// Its words become the card's tags.
    Tags,
    /// Left out, and counted.
    Out,
}

/// Why notes or rows were left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SkipWhy {
    /// An image occlusion note whose picture or shapes can't be read (decision 191).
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
    /// A card here left as it is: the file lacks its pictures, and which of
    /// them go where in its changed text can't be told.
    Pictures,
}

/// Why a media file isn't kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Why {
    Sound,
    /// Not an image Kata keeps (video and the like).
    NotAnImage,
    /// Over 20 MB.
    TooLarge,
    /// A card shows it but the file doesn't hold it.
    Missing,
}

/// A deck the import makes or adds to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedDeck {
    /// Top first, as the file has it.
    pub path: Vec<String>,
    /// The path joined with ` › `.
    pub name: String,
    pub cards: u32,
}

/// A source note type and what it becomes.
#[allow(clippy::struct_excessive_bools, reason = "separate facts about one type")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedType {
    /// What its fields' choices are kept by.
    pub id: String,
    pub name: String,
    /// What it was chosen to come in as, or else what it is.
    pub kind: CardKind,
    /// One of the source's own types, unchanged.
    pub stock: bool,
    /// Custom styling whose layout can't be kept.
    pub styled: bool,
    /// Its fields are read as the Markdown they hold.
    pub markdown: bool,
    pub notes: u32,
    pub fields: Vec<(String, Side)>,
    /// Where each field goes unless chosen.
    pub usual: Vec<Side>,
    /// Its cards are chosen to stay out.
    pub out: bool,
    /// The field that holds the shapes over a picture, which has no words.
    pub shapes: Option<usize>,
    /// The side none of its fields fill, which each of its cards lacks.
    pub lacks: Option<Side>,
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
    /// Matched cards that take the file's version under [`Again::Update`].
    pub to_update: u32,
    /// The same under [`Again::Replace`].
    pub to_replace: u32,
    /// Matched cards [`Again::ReadAgain`] makes again from the file.
    pub to_read: u32,
    /// Pictures' cards here that gain questions under [`Again::AddNewOnly`].
    pub to_add_to: u32,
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

/// How a card already here takes what the file has for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Joins {
    /// All of it, in place of its own.
    Not,
    /// All of it, keeping each question it asks that the file doesn't: a
    /// picture's parts are notes of their own, and may be in several files.
    Whole,
    /// Only the questions it doesn't ask yet.
    Questions,
}

/// One card to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedCard {
    pub card: ImportCard,
    pub joins: Joins,
    /// The collection a new card goes to, by its place in the plan's list;
    /// none for one already here, which stays where it is.
    pub into: Option<usize>,
    /// The file's images its fields link, by name, to store and relink.
    pub images: Vec<String>,
    /// Those its fields name that the file doesn't hold.
    pub missing: Vec<String>,
    /// Images written into its fields, linked as `inline:<n>`.
    pub inline: Vec<Vec<u8>>,
}

/// Everything the plan screen shows, and the cards to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportPlan {
    /// The app it came from, as the screen names it.
    pub source: String,
    /// The collections its decks go to, then any others its cards here are in.
    pub collections: Vec<ImportCollection>,
    /// Every deck and card the file holds, with what each comes in as.
    pub table: Table,
    pub decks: Vec<PlannedDeck>,
    pub types: Vec<PlannedType>,
    /// What converting the fields changed, over every card written.
    pub content: Changes,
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

/// The most characters of a card's front its row shows.
const LINE_CHARS: usize = 160;

/// The first line of a front written in Markdown, as plain words, for its
/// card's row: each cloze blanked and each box left out, as Kata's own
/// lists show it.
#[must_use]
pub fn front_line(kind: CardKind, markdown: &str) -> String {
    let shown = match kind {
        CardKind::Picture => kata_render::without_boxes(markdown, false),
        _ => kata_render::blank_clozes(markdown, false),
    };
    first_line(&kata_render::plain_text(&shown).text)
}

/// The first line of the first field that holds any words, for the row of a
/// note that can't be made into a card. Shapes over a picture aren't words.
#[must_use]
pub fn note_line(note: &Note) -> String {
    let fields = note.fields.iter().filter(|html| !html.contains(occlusion::MARK));
    fields.map(|html| first_line(&strip_tags(html))).find(|l| !l.is_empty()).unwrap_or_default()
}

fn first_line(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
    line.chars().take(LINE_CHARS).collect()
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

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// The tags a field holds: parted by commas, or by any space in a field
/// named for tags; elsewhere the words of one are joined, as a tag has no
/// spaces ("Very hard" is `Very-hard`).
fn field_tags(name: &str, html: &str) -> Vec<String> {
    let text = strip_tags(html);
    let spaced = name.to_lowercase().contains("tag") && !text.contains(',');
    text.split(|c: char| matches!(c, ',' | '\n') || spaced && c.is_whitespace())
        .map(|part| part.split_whitespace().collect::<Vec<_>>().join("-"))
        .map(|tag| tag.trim_start_matches('#').to_string())
        .filter(|tag| !tag.is_empty())
        .collect()
}
