// SPDX-License-Identifier: AGPL-3.0-or-later
//! The commands the webview may call, as plain functions over a `Library`
//! so they are tested without Tauri. Ids arrive as text and are parsed
//! here, with the core's own parsers; a bad one is an error, never a panic.

use std::str::FromStr;

pub mod demo;
pub mod drafts;
mod editing;
pub mod queued;
pub use editing::{
    CardEdit, CardInput, CardPreviewView, EditOutcomeView, EditableCardView, FieldName, MAX_LANGUAGE,
    add_cards, add_media, card_for_edit, edit_card, preview_card, set_deck_language, study_card,
    suspend_card,
};
pub use editing::{checked_edit, write_edit};

use kata_core::CoreError;
use kata_core::answer::{Accents, answer_of, typed_matches};
use kata_core::day::Day;
use kata_core::event::{CollectionField, DeckField, EntityRef};
use kata_core::ids::{CardId, CollectionId, DeckId, EventId, PromptKey, PromptRef};
use kata_core::model::{CardKind, Grade, StudyMode};
use kata_core::settings::{FinalCards, Holiday, Setting};
use kata_core::store::{
    Archived, Ask, BrowsePage, BrowseQuery, CardSort, CardState, CollectionSummary, DeckSummary,
    DeleteCounts, Deleted, Library, Scope, StudyPage, StudyQuery, Today, UnusedMedia,
};
use serde::{Deserialize, Serialize};

pub use kata_api::names::NameProblem;
use kata_api::names::checked_name;

/// Why the library couldn't be opened, in the words the screen explains.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum OpenFailure {
    /// Written by a newer Kata.
    Newer,
    /// Held by another program (another copy of Kata) past the wait.
    Locked,
    /// Not a library, or damaged.
    Damaged,
    /// The disk refused: full, gone, or no permission.
    Disk,
    /// Anything else: a fault while opening, or a library that opened but
    /// can't be read.
    Unknown,
}

/// The library couldn't be opened: why, and the folder it is in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenFailed {
    pub reason: OpenFailure,
    pub folder: String,
}

/// How far the instant that names the user's day may be from the library's
/// clock: a session keeps the day it began on for a day and a half, and
/// anything further is a mistake.
pub const DAY_WINDOW_MS: i64 = 36 * 3_600_000;

/// The longest typed answer checked, in characters: far past any answer a
/// prompt asks (60), and short enough to check at once.
pub const MAX_TYPED_CHARS: usize = 1_000;

/// What the webview hears when a command can't answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CommandError {
    /// The library couldn't be opened; every command says so.
    OpenFailed(OpenFailed),
    /// An id that isn't one, as the webview sent it (cut short).
    BadId { id: String },
    /// A name the user typed that can't be used, and why.
    BadName { reason: NameProblem },
    /// Something else the webview sent that can't be used (a list position,
    /// a page size, a day), in words for the log.
    BadInput { message: String },
    /// A time zone name the time zone database doesn't hold, as sent.
    UnknownZone { zone: String },
    /// The card, review, deck or collection asked about is gone (deleted,
    /// or no longer asks that prompt) since it was shown. The study and
    /// naming commands say this.
    Gone,
    /// A field past 256 KB, or an image past 20 MB, by name.
    TooLarge { field: FieldName },
    /// Bytes that aren't a PNG, JPEG, GIF, WebP or SVG image.
    NotAnImage,
    /// A file to import that can't be read, in words for the person
    /// importing it: what's wrong, and what to do.
    Unreadable { message: String },
    /// Anything else, in words for the log; the screen shows its own.
    Failed { message: String },
    /// A read that offers cards, refused while `answers` given can't be
    /// written yet (a write failed, or the writes kept from last time
    /// stopped): it would offer them again. Saving them first answers it.
    /// `elsewhere` when those kept wait because another Kata holds the
    /// data folder; `unlocked`, how many of them wait because this Kata
    /// holds no lock on it.
    AnswersWaiting { answers: u32, elsewhere: bool, unlocked: u32 },
    /// Refused for now, while something else finishes (another library
    /// opening, an import, a `kata` command at work), in words for the
    /// person: what is at work, and when to try again.
    NotYet { message: String },
}

impl CommandError {
    /// The library's error, with a missing card, review, deck or
    /// collection as `Gone`.
    fn or_gone(e: CoreError) -> Self {
        match e {
            CoreError::NotFound(_) => Self::Gone,
            e => e.into(),
        }
    }
}

impl From<CoreError> for CommandError {
    fn from(e: CoreError) -> Self {
        match e {
            CoreError::BadCursor | CoreError::InvalidInput(_) => Self::BadInput { message: e.to_string() },
            CoreError::UnknownZone(zone) => Self::UnknownZone { zone: zone.chars().take(64).collect() },
            _ => Self::Failed { message: e.to_string() },
        }
    }
}

impl From<kata_api::TooLarge> for CommandError {
    fn from(e: kata_api::TooLarge) -> Self {
        Self::TooLarge { field: e.field }
    }
}

impl From<NameProblem> for CommandError {
    fn from(reason: NameProblem) -> Self {
        Self::BadName { reason }
    }
}

/// What the webview asks a list for; the deck's id as text.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrowseInput {
    pub text: String,
    pub deck: Option<String>,
    /// Only the deck's own cards; left out, everything inside it too.
    #[serde(default)]
    pub own: bool,
    /// Only drafts and cards with a suggested change; left out, drafts are
    /// left out of the list.
    #[serde(default)]
    pub drafts: bool,
    /// Only cards in one of these states; a filter left out lets every card
    /// through, and one with nothing chosen lets none.
    #[serde(default)]
    pub states: Option<Vec<CardState>>,
    /// Only cards in one of these decks themselves, by id.
    #[serde(default)]
    pub decks: Option<Vec<String>>,
    #[serde(default)]
    pub kinds: Option<Vec<CardKind>>,
    /// Only cards with one of these tags, or one under it.
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    /// Only cards often forgotten.
    #[serde(default)]
    pub forgotten: bool,
    /// Only suspended cards, or none of them; left out, both.
    #[serde(default)]
    pub suspended: Option<bool>,
    /// The order; left out, deck by deck.
    #[serde(default)]
    pub sort: Option<CardSort>,
}

impl BrowseInput {
    /// What the library is asked, its ids read.
    ///
    /// # Errors
    /// `BadId` for a deck that isn't an id.
    fn query(self) -> Result<BrowseQuery, CommandError> {
        let deck = self.deck.as_deref().map(deck_id).transpose()?;
        let decks =
            self.decks.map(|ids| ids.iter().map(|id| deck_id(id)).collect::<Result<_, _>>()).transpose()?;
        Ok(BrowseQuery {
            text: self.text,
            deck,
            own: self.own,
            states: self.states,
            decks,
            kinds: self.kinds,
            tags: self.tags,
            forgotten: self.forgotten,
            suspended: self.suspended,
            sort: self.sort,
            drafts: self.drafts,
        })
    }
}

/// Where to study, as the webview sends it; a deck's id as text.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum ScopeInput {
    All,
    Deck { deck: String },
}

/// The user's day, as the webview sends it: the device's time zone, by its
/// IANA name, and an instant in the day (ms), now or when a session began.
/// The core works out the day's date and edges.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DayInput {
    pub zone: String,
    pub now: i64,
}

/// What a study session asks, as the webview sends it: `day` is the user's
/// day; `cards` the most cards it asks, or `None` for all.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StudyInput {
    pub scope: ScopeInput,
    pub mode: StudyMode,
    pub day: DayInput,
    pub cards: Option<u32>,
    /// What Flip asks: today's offer unless told otherwise.
    #[serde(default)]
    pub ask: Ask,
    /// Every prompt the session has been given, answered or not; every page
    /// leaves them out, and counts without them, and a later page of today's
    /// offer is refused with fewer than it gave.
    #[serde(default)]
    pub holding: Vec<PromptInput>,
}

/// One prompt, as the webview sends it: the card's id and the prompt's key
/// (`front`, `back`, `c1`...) as text.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PromptInput {
    pub card: String,
    pub key: String,
}

/// An answer just recorded: the review, to undo it by, and when its prompt
/// is next due.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reviewed {
    pub review: String,
    pub due_ms: Option<i64>,
}

/// Whether a typed answer is right, and the answer the prompt asks for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TypedVerdict {
    pub right: bool,
    pub expected: String,
}

/// A card to show, its fields as safe HTML.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardView {
    pub id: CardId,
    pub deck: DeckId,
    pub kind: CardKind,
    pub front_html: String,
    pub back_html: String,
    pub extra_html: String,
    pub state: CardState,
    pub suspended: bool,
    pub tags: Vec<String>,
    /// A picture card's boxes that can't be read, as written: they ask
    /// nothing, so the card's page says so.
    pub broken_boxes: Vec<String>,
}

/// The versions the app is built from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub render_version: u32,
    pub schema_version: u32,
}

#[must_use]
pub fn app_info() -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        render_version: kata_render::RENDER_VERSION,
        schema_version: kata_core::store::SCHEMA_VERSION,
    }
}

/// Every live deck with its counts, today's on the user's day.
///
/// # Errors
/// As [`checked_day`]; the library's own errors.
pub fn decks(lib: &Library, day: &DayInput) -> Result<DeckList, CommandError> {
    let day = checked_day(lib, day)?;
    Ok(DeckList { decks: lib.decks(&day)?, day })
}

/// What the Stats screen shows, on the user's day.
///
/// # Errors
/// As [`checked_day`]; the library's own errors.
pub fn stats(lib: &Library, day: &DayInput) -> Result<kata_core::store::StatsView, CommandError> {
    let day = checked_day(lib, day)?;
    Ok(lib.stats(&day)?)
}

/// Every deck with its counts, and the day they were counted for.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct DeckList {
    pub day: Day,
    pub decks: Vec<DeckSummary>,
}

/// Every live collection.
///
/// # Errors
/// The library's own errors.
pub fn collections(lib: &Library) -> Result<Vec<CollectionSummary>, CommandError> {
    Ok(lib.collections()?)
}

/// A page of the cards `query` matches, after `after`.
///
/// # Errors
/// `BadId` for a deck that isn't an id; `BadInput` for a list position no
/// page gave, or a limit outside 1 to 500; the library's own errors.
pub fn browse(
    lib: &Library,
    query: BrowseInput,
    after: Option<&str>,
    limit: u32,
) -> Result<BrowsePage, CommandError> {
    Ok(lib.browse(&query.query()?, after, limit)?)
}

/// The page of the same list starting at row `index`, with the count: for a
/// jump, or reading a list again after the library changed.
///
/// # Errors
/// `BadId` for a deck that isn't an id; `BadInput` for a limit outside 1 to
/// 500; the library's own errors.
pub fn browse_at(
    lib: &Library,
    query: BrowseInput,
    index: u32,
    limit: u32,
) -> Result<BrowsePage, CommandError> {
    Ok(lib.browse_at(&query.query()?, index, limit)?)
}

/// The tags on the cards in `deck` and the decks inside it, or on every
/// card for none, A to Z: what a list can be filtered by.
///
/// # Errors
/// `BadId`; the library's own errors.
pub fn tags_used(lib: &Library, deck: Option<&str>) -> Result<Vec<String>, CommandError> {
    Ok(lib.tags_used(deck.map(deck_id).transpose()?)?)
}

/// The card, to show; `None` when it is missing or deleted.
///
/// # Errors
/// `BadId`; the library's own errors.
pub fn card(lib: &Library, id: &str) -> Result<Option<CardView>, CommandError> {
    let id = card_id(id)?;
    let (Some(detail), Some(state)) = (lib.card(id)?, lib.card_state(id)?) else {
        return Ok(None);
    };
    Ok(Some(CardView {
        id: detail.id,
        deck: detail.deck,
        kind: detail.kind,
        front_html: detail.front_html,
        back_html: detail.back_html,
        extra_html: detail.extra_html,
        state,
        suspended: detail.suspended,
        tags: detail.tags,
        broken_boxes: if detail.kind == CardKind::Picture {
            kata_render::Picture::read(&detail.front).broken.into_iter().map(Into::into).collect()
        } else {
            Vec::new()
        },
    }))
}

/// Make a deck with a checked name, in `collection` or none; its id.
///
/// # Errors
/// `BadName`, `BadId`; the library's own errors (a deleted collection).
pub fn create_deck(lib: &mut Library, name: &str, collection: Option<&str>) -> Result<String, CommandError> {
    let name = checked_name(name)?;
    let collection = collection.map(collection_id).transpose()?;
    lib.create_deck(&name, collection).map(|id| id.to_string()).map_err(CommandError::or_gone)
}

/// Make a collection with a checked name; its id.
///
/// # Errors
/// `BadName`; the library's own errors.
pub fn create_collection(lib: &mut Library, name: &str) -> Result<String, CommandError> {
    let name = checked_name(name)?;
    Ok(lib.create_collection(&name)?.to_string())
}

/// Give the deck a checked name.
///
/// # Errors
/// `BadId`, `BadName`; the library's own errors (a deleted deck).
pub fn rename_deck(lib: &mut Library, id: &str, name: &str) -> Result<(), CommandError> {
    let id = deck_id(id)?;
    let name = checked_name(name)?;
    lib.set_deck(id, vec![DeckField::Name(name)]).map_err(CommandError::or_gone)
}

/// Give the collection a checked name.
///
/// # Errors
/// `BadId`, `BadName`; the library's own errors (a deleted collection).
pub fn rename_collection(lib: &mut Library, id: &str, name: &str) -> Result<(), CommandError> {
    let id = collection_id(id)?;
    let name = checked_name(name)?;
    lib.set_collection(id, vec![CollectionField::Name(name)]).map_err(CommandError::or_gone)
}

/// The decks sent, each a deck's id.
fn deck_ids(ids: &[String]) -> Result<Vec<DeckId>, CommandError> {
    ids.iter().map(|id| deck_id(id)).collect()
}

/// Put the decks inside `parent`, or at the top of `collection` (or of no
/// collection) when `parent` is `None`: all of them, or none.
///
/// # Errors
/// `BadId`; the library's own errors (a deleted deck or collection, or a
/// move into the deck itself or a deck inside it).
pub fn move_decks(
    lib: &mut Library,
    ids: &[String],
    parent: Option<&str>,
    collection: Option<&str>,
) -> Result<(), CommandError> {
    let ids = deck_ids(ids)?;
    let parent = parent.map(deck_id).transpose()?;
    let collection = collection.map(collection_id).transpose()?;
    lib.move_decks(&ids, parent, collection).map_err(CommandError::or_gone)
}

/// Put the decks at the top of a new collection with a checked name; its id.
///
/// # Errors
/// `BadId`, `BadName`; the library's own errors, and then none is made.
pub fn move_decks_to_new(lib: &mut Library, ids: &[String], name: &str) -> Result<String, CommandError> {
    let ids = deck_ids(ids)?;
    let name = checked_name(name)?;
    lib.move_decks_to_new(&ids, &name).map(|id| id.to_string()).map_err(CommandError::or_gone)
}

/// Archive the decks: all of them, or none.
///
/// # Errors
/// `BadId`; the library's own errors (one deleted).
pub fn archive_decks(lib: &mut Library, ids: &[String]) -> Result<(), CommandError> {
    lib.archive_decks(&deck_ids(ids)?).map_err(CommandError::or_gone)
}

/// A deck or collection named by its kind and id.
///
/// # Errors
/// `BadId` for another kind, or an id Kata doesn't write.
pub fn deck_or_collection(kind: &str, id: &str) -> Result<EntityRef, CommandError> {
    match kind {
        "deck" => Ok(EntityRef::Deck(deck_id(id)?)),
        "collection" => Ok(EntityRef::Collection(collection_id(id)?)),
        _ => Err(CommandError::BadId { id: kind.chars().take(64).collect() }),
    }
}

/// Archive or restore a deck or collection (decision 118).
///
/// # Errors
/// `BadId`; the library's own errors (one deleted).
pub fn set_archived(lib: &mut Library, kind: &str, id: &str, archived: bool) -> Result<(), CommandError> {
    let target = deck_or_collection(kind, id)?;
    lib.set_archived(target, archived).map_err(CommandError::or_gone)
}

/// The decks Home leaves out (archived, or under or in something archived).
///
/// # Errors
/// The library's own errors.
pub fn hidden_decks(lib: &Library, day: &DayInput) -> Result<Vec<DeckSummary>, CommandError> {
    let day = checked_day(lib, day)?;
    Ok(lib.hidden_decks(&day)?)
}

/// What deleting the decks would take, for the question before it.
///
/// # Errors
/// `BadId`; the library's own errors (a deleted deck).
pub fn delete_counts(lib: &Library, ids: &[String]) -> Result<DeleteCounts, CommandError> {
    lib.deck_counts(&deck_ids(ids)?).map_err(CommandError::or_gone)
}

/// Delete the decks with everything inside them, all or none; says how much
/// it took.
///
/// # Errors
/// `BadId`; the library's own errors (a deleted deck).
pub fn delete_decks(lib: &mut Library, ids: &[String]) -> Result<DeleteCounts, CommandError> {
    lib.delete_decks(&deck_ids(ids)?).map_err(CommandError::or_gone)
}

/// What a collection holds, archived decks too, for the question before
/// deleting it.
///
/// # Errors
/// `BadId`; the library's own errors (a deleted collection).
pub fn collection_counts(lib: &Library, id: &str) -> Result<DeleteCounts, CommandError> {
    lib.collection_counts(collection_id(id)?).map_err(CommandError::or_gone)
}

/// Delete a collection, with its decks or (`keep_decks`) leaving them in no
/// collection; says how much went with it (decision 195).
///
/// # Errors
/// `BadId`; the library's own errors (a deleted collection).
pub fn delete_collection(
    lib: &mut Library,
    id: &str,
    keep_decks: bool,
) -> Result<DeleteCounts, CommandError> {
    let id = collection_id(id)?;
    if keep_decks {
        lib.delete(EntityRef::Collection(id)).map(|()| DeleteCounts::default())
    } else {
        lib.delete_collection(id)
    }
    .map_err(CommandError::or_gone)
}

/// The decks and collections archived themselves, by name (decision 118).
///
/// # Errors
/// The library's own errors.
pub fn archived(lib: &Library) -> Result<Vec<Archived>, CommandError> {
    Ok(lib.archived()?)
}

/// The deletes of the last 30 days, newest first (decision 122).
///
/// # Errors
/// The library's own errors.
pub fn recently_deleted(lib: &Library) -> Result<Vec<Deleted>, CommandError> {
    Ok(lib.recently_deleted(lib.now_ms())?)
}

/// Bring back all one delete took.
///
/// # Errors
/// `BadId`; the library's own errors (nothing by that id deleted).
pub fn restore_deleted(lib: &mut Library, kind: &str, id: &str) -> Result<(), CommandError> {
    let target = match kind {
        "card" => EntityRef::Card(card_id(id)?),
        _ => deck_or_collection(kind, id)?,
    };
    lib.restore_deleted(target).map_err(CommandError::or_gone)
}

/// A page of the prompts a study session asks, after `after` (a page's
/// `next`).
///
/// # Errors
/// `BadId` for a deck that isn't an id; a day [`checked_day`] refuses;
/// `BadInput` for a session of 0 cards, a list position no page gave, or a
/// limit outside 1 to 500; the library's own errors.
pub fn study(
    lib: &Library,
    input: &StudyInput,
    after: Option<&str>,
    limit: u32,
) -> Result<StudyPage, CommandError> {
    let query = StudyQuery {
        scope: scope(&input.scope)?,
        mode: input.mode,
        day: checked_day(lib, &input.day)?,
        cards: input.cards,
        ask: input.ask,
    };
    let holding = input.holding.iter().map(prompt_ref).collect::<Result<Vec<_>, _>>()?;
    Ok(lib.study_holding(&query, after, limit, &holding)?)
}

/// The workload settings, each its value or its default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkloadView {
    pub daily_minutes: Option<u32>,
    pub easy_days: Vec<u8>,
    pub holidays: Vec<Holiday>,
    pub new_per_day: u32,
    pub early_days: u32,
    pub current_share: u32,
    pub current_days: u32,
    pub near_days: u32,
    pub final_days: u32,
    /// `"likely_forget"` or `"every_card"`.
    pub final_cards: &'static str,
    /// How cards from assistants and from other apps arrive: `"drafts"` or
    /// `"straight"`.
    pub assistant_cards: &'static str,
    pub tool_cards: &'static str,
}

/// The workload settings as they stand.
///
/// # Errors
/// The library's own errors.
pub fn workload(lib: &Library) -> Result<WorkloadView, CommandError> {
    let w = lib.workload()?;
    Ok(WorkloadView {
        daily_minutes: w.daily_minutes,
        easy_days: w.easy_days,
        holidays: w.holidays,
        new_per_day: w.new_per_day,
        early_days: w.early_days,
        current_share: w.current_share,
        current_days: w.current_days,
        near_days: w.near_days,
        final_days: w.final_days,
        final_cards: match w.final_cards {
            FinalCards::LikelyForget => "likely_forget",
            FinalCards::EveryCard => "every_card",
        },
        assistant_cards: w.assistant_cards.name(),
        tool_cards: w.tool_cards.name(),
    })
}

/// Set the setting `name` (as `docs/data-model.md` names it) to `value`,
/// JSON text.
///
/// # Errors
/// `BadInput` for a name no setting has or a value it doesn't take; the
/// library's own errors.
pub fn set_setting(lib: &mut Library, name: &str, value: &str) -> Result<(), CommandError> {
    let setting: Setting = name.parse()?;
    Ok(lib.set_setting(setting, value)?)
}

/// Set a deck's assessment dates (`YYYY-MM-DD`), its nice-to-learn mark,
/// or both; one left out is left as it is.
///
/// # Errors
/// `BadId`; `BadInput` for a date that isn't one; `Gone` for a deck
/// deleted since it was shown; the library's own errors.
pub fn set_deck_course(
    lib: &mut Library,
    deck: &str,
    assessments: Option<Vec<String>>,
    nice: Option<bool>,
) -> Result<(), CommandError> {
    let deck = deck_id(deck)?;
    let mut fields = Vec::new();
    if let Some(dates) = assessments {
        fields.push(DeckField::Assessments(dates));
    }
    if let Some(nice) = nice {
        fields.push(DeckField::Nice(nice));
    }
    if fields.is_empty() {
        return Ok(());
    }
    lib.set_deck(deck, fields).map_err(CommandError::or_gone)
}

/// Record an answer to a prompt, timed by the library's clock.
///
/// # Errors
/// `BadId` for a card that isn't an id; `BadInput` for a key that isn't
/// one; `Gone` when the card is deleted or no longer asks the prompt; the
/// library's own errors.
pub fn review(
    lib: &mut Library,
    prompt: &PromptInput,
    grade: Grade,
    mode: StudyMode,
    duration_ms: u32,
) -> Result<Reviewed, CommandError> {
    let prompt = prompt_ref(prompt)?;
    let reviewed = lib.review(prompt, grade, mode, duration_ms).map_err(CommandError::or_gone)?;
    Ok(Reviewed { review: reviewed.review.to_string(), due_ms: reviewed.schedule.due_ms })
}

/// Record an answer given at `at_ms` (it waited in the write queue); the
/// review, to undo it by.
///
/// # Errors
/// `Gone` when the card is deleted or no longer asks the prompt; the
/// library's own errors.
pub fn review_at(
    lib: &mut Library,
    prompt: PromptRef,
    grade: Grade,
    mode: StudyMode,
    duration_ms: u32,
    at_ms: i64,
) -> Result<EventId, CommandError> {
    Ok(lib.review_at(prompt, grade, mode, duration_ms, at_ms).map_err(CommandError::or_gone)?.review)
}

/// Undo an answer on every device. Undoing one already undone does
/// nothing.
///
/// # Errors
/// `BadId` for a review that isn't one as `review` writes it; `Gone` when
/// no such review is stored; the library's own errors.
pub fn retract(lib: &mut Library, review: &str) -> Result<(), CommandError> {
    retract_event(lib, parse_id(review)?)
}

/// Undo the answer `review` on every device.
///
/// # Errors
/// `Gone` when no such review is stored; the library's own errors.
pub fn retract_event(lib: &mut Library, review: EventId) -> Result<(), CommandError> {
    lib.retract(review).map_err(CommandError::or_gone)?;
    Ok(())
}

/// Check a typed answer against the prompt's own.
///
/// # Errors
/// `BadId`; `BadInput` for a key that isn't one, an answer over
/// [`MAX_TYPED_CHARS`] characters, or a prompt with no answer to type;
/// `Gone` when the card is deleted or no longer asks the prompt; the
/// library's own errors.
pub fn check_typed(
    lib: &Library,
    prompt: &PromptInput,
    given: &str,
    accents: Accents,
) -> Result<TypedVerdict, CommandError> {
    let prompt = prompt_ref(prompt)?;
    if given.chars().nth(MAX_TYPED_CHARS).is_some() {
        return Err(CommandError::BadInput {
            message: format!("an answer is at most {MAX_TYPED_CHARS} characters"),
        });
    }
    let card = lib.card(prompt.card)?.ok_or(CommandError::Gone)?;
    if !card.prompts.iter().any(|(key, _)| *key == prompt.key) {
        return Err(CommandError::Gone);
    }
    let expected = answer_of(card.kind, prompt.key, &card.front, &card.back)
        .ok_or_else(|| CommandError::BadInput { message: "this prompt has no answer to type".into() })?;
    Ok(TypedVerdict { right: typed_matches(&expected, given, accents), expected: expected.text })
}

/// The earliest time after now that a prompt in `scope` falls due, with
/// the date it falls on in the user's time zone (`day`'s).
///
/// # Errors
/// `BadId` for a deck that isn't an id; as [`checked_day`]; the library's
/// own errors.
pub fn next_due(
    lib: &Library,
    scope_input: &ScopeInput,
    day: &DayInput,
) -> Result<Option<NextDue>, CommandError> {
    checked_day(lib, day)?;
    let Some(at) = lib.next_due(scope(scope_input)?)? else { return Ok(None) };
    Ok(Some(NextDue { at, local_day: Day::in_zone(&day.zone, at)?.local_day() }))
}

/// When the next review falls due, and on which of the user's dates.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NextDue {
    /// The instant (ms).
    pub at: i64,
    /// The date the core counts it on, as days since 1970-01-01.
    pub local_day: i32,
}

/// What today offers on the user's day.
///
/// # Errors
/// A day [`checked_day`] refuses; the library's own errors.
pub fn today(lib: &Library, day: &DayInput) -> Result<Today, CommandError> {
    Ok(lib.today(&checked_day(lib, day)?)?)
}

/// Catching up on the user's day: the days the due work waiting today
/// takes, or `None`. Home asks for it after [`today`]'s counts.
///
/// # Errors
/// A day [`checked_day`] refuses; the library's own errors.
pub fn catching_up(lib: &Library, day: &DayInput) -> Result<Option<u32>, CommandError> {
    Ok(lib.catching_up(&checked_day(lib, day)?)?)
}

/// The user's day, worked out from its time zone and instant.
///
/// # Errors
/// `UnknownZone` for a zone the time zone database doesn't hold;
/// `BadInput` for an instant more than [`DAY_WINDOW_MS`] from the library's
/// clock.
pub fn checked_day(lib: &Library, day: &DayInput) -> Result<Day, CommandError> {
    if day.now.abs_diff(lib.now_ms()) > DAY_WINDOW_MS.unsigned_abs() {
        return Err(CommandError::BadInput { message: format!("no day is near the instant {}", day.now) });
    }
    Ok(Day::in_zone(&day.zone, day.now)?)
}

fn scope(input: &ScopeInput) -> Result<Scope, CommandError> {
    Ok(match input {
        ScopeInput::All => Scope::All,
        ScopeInput::Deck { deck } => Scope::Deck(deck_id(deck)?),
    })
}

/// The prompt `input` names, parsed with the core's own parsers.
///
/// # Errors
/// `BadId` or `BadInput` when the card id or the prompt key isn't one.
pub fn prompt_ref(input: &PromptInput) -> Result<PromptRef, CommandError> {
    let key: PromptKey = input.key.parse().map_err(|_| CommandError::BadInput {
        message: format!("not a prompt key: {:?}", input.key.chars().take(16).collect::<String>()),
    })?;
    Ok(PromptRef { card: card_id(&input.card)?, key })
}

/// An id sent by the webview, of any kind.
fn parse_id<T: FromStr>(text: &str) -> Result<T, CommandError> {
    text.parse().map_err(|_| CommandError::BadId { id: text.chars().take(64).collect() })
}

/// A deck id sent by the webview.
///
/// # Errors
/// `BadId` for anything but an id as Kata writes one.
pub fn deck_id(text: &str) -> Result<DeckId, CommandError> {
    parse_id(text)
}

/// A card id sent by the webview.
///
/// # Errors
/// `BadId` for anything but an id as Kata writes one.
pub fn card_id(text: &str) -> Result<CardId, CommandError> {
    parse_id(text)
}

/// A collection id sent by the webview.
///
/// # Errors
/// `BadId` for anything but an id as Kata writes one.
pub fn collection_id(text: &str) -> Result<CollectionId, CommandError> {
    parse_id(text)
}

/// Images no card uses: how many, and the room they take.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Unused {
    pub count: u32,
    pub bytes: u64,
}

/// The images no card uses on this device, leaving out any added or kept
/// again in the last day (decision 156).
///
/// # Errors
/// The library's own errors.
pub fn unused(lib: &Library) -> Result<Unused, CommandError> {
    let unused: Vec<_> = lib.unused_media()?.into_iter().filter(UnusedMedia::is_image).collect();
    Ok(Unused {
        count: u32::try_from(unused.len()).unwrap_or(u32::MAX),
        bytes: unused.iter().map(|m| m.bytes).sum(),
    })
}

/// Removes the images no card uses from this device; the folder lets them
/// go once no device has used them for 30 days. Returns the bytes freed.
///
/// # Errors
/// The library's own errors, or a file that can't be removed.
pub fn remove_unused(lib: &mut Library) -> Result<u64, CommandError> {
    // Images only, as the page says: a long field kept beside a card is small, and left.
    let names: Vec<String> =
        lib.unused_media()?.into_iter().filter(UnusedMedia::is_image).map(|m| m.name).collect();
    Ok(lib.remove_media(&names)?)
}

/// Exports the library to `path`: written beside it, under a hidden name
/// of its own, and put there once whole, so a failure part way never
/// leaves a cut-short file under the chosen name, and no other file is
/// touched.
///
/// # Errors
/// The library's own errors, or the file can't be written.
pub fn export_to(lib: &Library, path: &std::path::Path) -> Result<(), CommandError> {
    use std::io::Write as _;
    if lib.file().is_some_and(|file| is_library_file(file, path)) {
        return Err(CommandError::Failed {
            message: "the export can't replace the library itself: choose another name".into(),
        });
    }
    let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    // Cut short so the whole stays within the 255 bytes a name may have:
    // a dot, the name, a dot, 32 for the id, and ".part".
    let mut keep = name.len().min(255 - 39);
    while !name.is_char_boundary(keep) {
        keep -= 1;
    }
    let part = path.with_file_name(format!(".{}.{}.part", &name[..keep], uuid::Uuid::new_v4().simple()));
    let written = (|| -> Result<(), CommandError> {
        let file = std::fs::OpenOptions::new().write(true).create_new(true).open(&part);
        let mut out = std::io::BufWriter::new(file.map_err(export_failed)?);
        lib.export(&mut out)?;
        out.flush().map_err(export_failed)?;
        out.into_inner().map_err(|e| export_failed(e.into_error()))?.sync_all().map_err(export_failed)?;
        std::fs::rename(&part, path).map_err(export_failed)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    written
}

/// An export written to a folder of its own, for the iPhone's Files picker
/// to save a copy of (decision 155). The file and its folder are removed
/// when this is dropped, whatever the picker did.
#[derive(Debug)]
pub struct StagedExport {
    folder: std::path::PathBuf,
    file: std::path::PathBuf,
}

impl StagedExport {
    /// The export, named as the picker offers it.
    #[must_use]
    pub fn path(&self) -> &std::path::Path {
        &self.file
    }
}

impl Drop for StagedExport {
    fn drop(&mut self) {
        // Best effort: the system clears its temporary folder in time.
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// Writes the export as `Kata export.jsonl` in a new folder of its own
/// inside `staging`, for the picker to save a copy of.
///
/// # Errors
/// As [`export_to`], or the folder can't be made.
pub fn stage_export(lib: &Library, staging: &std::path::Path) -> Result<StagedExport, CommandError> {
    let folder = staging.join(uuid::Uuid::new_v4().simple().to_string());
    std::fs::create_dir_all(&folder).map_err(export_failed)?;
    let staged = StagedExport { file: folder.join("Kata export.jsonl"), folder };
    export_to(lib, &staged.file)?;
    Ok(staged)
}

/// Whether `path` is the library's file `file`, or one SQLite keeps
/// beside it, however the path is written (another case, a link).
fn is_library_file(file: &std::path::Path, path: &std::path::Path) -> bool {
    // A file that isn't there yet can't be the library's.
    let Ok(there) = std::fs::metadata(path) else { return false };
    let base = file.as_os_str();
    ["", "-wal", "-shm", "-journal"].iter().any(|end| {
        let mut name = base.to_os_string();
        name.push(end);
        std::fs::metadata(&name).is_ok_and(|own| same_file(&own, &there))
    })
}

#[cfg(unix)]
fn same_file(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    (a.dev(), a.ino()) == (b.dev(), b.ino())
}

#[cfg(not(unix))]
fn same_file(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    a.len() == b.len() && a.modified().ok() == b.modified().ok() && a.created().ok() == b.created().ok()
}

fn export_failed(error: impl std::fmt::Display) -> CommandError {
    CommandError::Failed { message: format!("the export couldn't be written: {error}") }
}

/// A point to rewind to, as the page sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RewindPointView {
    /// The point's key, handed back to preview or rewind to it.
    pub key: String,
    /// The hour's start, for showing.
    pub hour_ms: i64,
}

/// What rewinding to a point would undo, as the page sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RewindPreviewView {
    pub answers: u32,
    pub restored_answers: u32,
    pub edits: u32,
    pub added: u32,
    pub deleted: u32,
    pub settings: u32,
    /// Images it can't bring back.
    pub missing_images: u32,
}

/// What a rewind wrote, as the page sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RewindReportView {
    pub set: u32,
    pub deleted: u32,
    pub undone: u32,
    pub restored_answers: u32,
}

/// A rewind done, as the page sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RewindView {
    /// The point it rewound to.
    pub point: String,
    /// The point that undoes it: just before its first change.
    pub undo: String,
    pub at_ms: i64,
}

impl From<kata_core::store::RewindPoint> for RewindPointView {
    fn from(p: kata_core::store::RewindPoint) -> Self {
        RewindPointView { key: p.key, hour_ms: p.hour_ms }
    }
}

impl From<kata_core::store::RewindPreview> for RewindPreviewView {
    fn from(p: kata_core::store::RewindPreview) -> Self {
        RewindPreviewView {
            answers: p.answers,
            restored_answers: p.restored_answers,
            edits: p.edits,
            added: p.added,
            deleted: p.deleted,
            settings: p.settings,
            missing_images: u32::try_from(p.missing_images.len()).unwrap_or(u32::MAX),
        }
    }
}

impl From<kata_core::store::RewindReport> for RewindReportView {
    fn from(r: kata_core::store::RewindReport) -> Self {
        RewindReportView {
            set: r.set,
            deleted: r.deleted,
            undone: r.undone,
            restored_answers: r.restored_answers,
        }
    }
}

/// The points the library can be rewound to, newest first.
///
/// # Errors
/// The library's own errors.
pub fn rewind_points(lib: &Library) -> Result<Vec<RewindPointView>, CommandError> {
    Ok(lib.rewind_points()?.into_iter().map(Into::into).collect())
}

/// What rewinding to `point` would undo.
///
/// # Errors
/// `BadInput` for a point that isn't one; the library's own errors.
pub fn rewind_preview(lib: &Library, point: &str) -> Result<RewindPreviewView, CommandError> {
    Ok(lib.rewind_preview(point)?.into())
}

/// Rewind to `point`, telling `progress` how far it has got (done, total).
///
/// # Errors
/// `BadInput` for a point that isn't one; the library's own errors.
pub fn rewind(
    lib: &mut Library,
    point: &str,
    progress: &dyn Fn(u32, u32),
) -> Result<RewindReportView, CommandError> {
    Ok(lib.rewind(point, progress)?.into())
}

/// The rewinds done, newest first, each with the point that undoes it.
///
/// # Errors
/// The library's own errors.
pub fn rewinds(lib: &Library) -> Result<Vec<RewindView>, CommandError> {
    let mut views = Vec::new();
    for record in lib.rewinds()?.into_iter().rev() {
        let undo = match lib.undo_point(&record) {
            Ok(undo) => undo,
            // A rewind with nothing before it can't be undone, nor can one
            // whose record doesn't read (a newer Kata's), so neither is offered.
            Err(CoreError::NotFound(_) | CoreError::InvalidInput(_)) => continue,
            Err(e) => return Err(e.into()),
        };
        views.push(RewindView { point: record.point, undo, at_ms: record.at_ms });
    }
    Ok(views)
}
