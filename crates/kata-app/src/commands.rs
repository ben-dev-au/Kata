// SPDX-License-Identifier: AGPL-3.0-or-later
//! The commands the webview may call, as plain functions over a `Library`
//! so they are tested without Tauri. Ids arrive as text and are parsed
//! here, with the core's own parsers; a bad one is an error, never a panic.

use std::collections::{HashMap, HashSet};
use std::hash::BuildHasher;
use std::str::FromStr;

mod editing;
pub use editing::{
    CardEdit, CardInput, CardPreviewView, EditOutcomeView, EditableCardView, FieldName, MAX_LANGUAGE,
    add_cards, add_media, card_for_edit, edit_card, preview_card, set_deck_language, study_card,
};
pub(crate) use editing::{checked_edit, write_edit};

use kata_core::CoreError;
use kata_core::answer::{Accents, answer_of, typed_matches};
use kata_core::event::DeckField;
use kata_core::ids::{CardId, CollectionId, DeckId, EventId, PromptKey, PromptRef};
use kata_core::model::{CardKind, Grade, StudyMode};
use kata_core::settings::{FinalCards, Holiday, Setting};
use kata_core::store::{
    Ask, BrowsePage, BrowseQuery, CardState, CollectionSummary, DayInfo, DeckSummary, Library, Scope,
    StudyPage, StudyQuery, Today,
};
use serde::{Deserialize, Serialize};

pub use crate::names::NameProblem;
use crate::names::checked_name;
use crate::state::OpenFailed;

/// How far the start of the user's day may be from the library's clock:
/// a day and a half either way covers every time zone, and anything else
/// is a mistake.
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
    /// The card, review, deck or collection asked about is gone (deleted,
    /// or no longer asks that prompt) since it was shown. The study and
    /// naming commands say this.
    Gone,
    /// A field past 256 KB, or an image past 20 MB, by name.
    TooLarge { field: FieldName },
    /// Bytes that aren't a PNG, JPEG, GIF or WebP image.
    NotAnImage,
    /// Anything else, in words for the log; the screen shows its own.
    Failed { message: String },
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
            _ => Self::Failed { message: e.to_string() },
        }
    }
}

impl From<NameProblem> for CommandError {
    fn from(reason: NameProblem) -> Self {
        Self::BadName { reason }
    }
}

/// What the webview asks a list for; the deck's id as text.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrowseInput {
    pub text: String,
    pub state: Option<CardState>,
    pub deck: Option<String>,
}

/// Where to study, as the webview sends it; a deck's id as text.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum ScopeInput {
    All,
    Deck { deck: String },
}

/// The user's day, as the webview sends it: when it starts and the next
/// starts, in ms, and its date as days since 1970-01-01, all in the
/// device's own time zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DayInput {
    pub day_start: i64,
    pub next_day_start: i64,
    pub local_day: i32,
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
    /// Every prompt the session has been given, answered or not; a later
    /// page of today's offer leaves them out, and is refused with fewer than
    /// it gave.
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

/// Every live deck with its counts, reviews counted from `day_start`
/// (the start of the user's day, in ms).
///
/// # Errors
/// `BadInput` for a day start more than [`DAY_WINDOW_MS`] from the
/// library's clock; the library's own errors.
pub fn decks(lib: &Library, day_start: i64) -> Result<Vec<DeckSummary>, CommandError> {
    Ok(lib.decks(checked_day(lib, day_start)?)?)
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
    let deck = query.deck.as_deref().map(deck_id).transpose()?;
    let query = BrowseQuery { text: query.text, state: query.state, deck };
    Ok(lib.browse(&query, after, limit)?)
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
    let deck = query.deck.as_deref().map(deck_id).transpose()?;
    let query = BrowseQuery { text: query.text, state: query.state, deck };
    Ok(lib.browse_at(&query, index, limit)?)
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

/// Put the deck in `collection`, or in none.
///
/// # Errors
/// `BadId`; the library's own errors (a deleted deck or collection).
pub fn move_deck(lib: &mut Library, id: &str, collection: Option<&str>) -> Result<(), CommandError> {
    let id = deck_id(id)?;
    let collection = collection.map(collection_id).transpose()?;
    lib.set_deck(id, vec![DeckField::Collection(collection)]).map_err(CommandError::or_gone)
}

/// A page of the prompts a study session asks, after `after` (a page's
/// `next`).
///
/// # Errors
/// `BadId` for a deck that isn't an id; `BadInput` for a day start more
/// than [`DAY_WINDOW_MS`] from the library's clock, a session of 0 cards, a
/// list position no page gave, or a limit outside 1 to 500; the library's
/// own errors.
pub fn study(
    lib: &Library,
    input: &StudyInput,
    after: Option<&str>,
    limit: u32,
) -> Result<StudyPage, CommandError> {
    let query = StudyQuery {
        scope: scope(&input.scope)?,
        mode: input.mode,
        day: checked_day_info(lib, &input.day)?,
        cards: input.cards,
        ask: input.ask,
    };
    let holding = input.holding.iter().map(prompt_ref).collect::<Result<Vec<_>, _>>()?;
    Ok(lib.study_holding(&query, after, limit, &holding)?)
}

/// As [`study`], leaving out the prompts in `out`: answered, the answers
/// not yet written.
///
/// # Errors
/// As [`study`].
pub fn study_leaving_out<S: BuildHasher>(
    lib: &Library,
    input: &StudyInput,
    after: Option<&str>,
    limit: u32,
    out: &HashSet<PromptRef, S>,
) -> Result<StudyPage, CommandError> {
    let mut after = after.map(str::to_owned);
    loop {
        let mut page = study(lib, input, after.as_deref(), limit)?;
        let asked = page.prompts.len();
        page.prompts.retain(|p| !out.contains(&p.view.prompt));
        let left_out = u32::try_from(asked - page.prompts.len()).unwrap_or(u32::MAX);
        page.total = page.total.map(|total| total.saturating_sub(left_out));
        // A page all left out is never given: a session would take it for
        // its last. The next is read in its place.
        if !page.prompts.is_empty() || page.next.is_none() {
            return Ok(page);
        }
        after = page.next;
    }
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
pub(crate) fn review_at(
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
pub(crate) fn retract_event(lib: &mut Library, review: EventId) -> Result<(), CommandError> {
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

/// The earliest time after now that a prompt in `scope` falls due.
///
/// # Errors
/// `BadId` for a deck that isn't an id; the library's own errors.
pub fn next_due(lib: &Library, scope_input: &ScopeInput) -> Result<Option<i64>, CommandError> {
    Ok(lib.next_due(scope(scope_input)?)?)
}

/// A day start within [`DAY_WINDOW_MS`] of the library's clock.
/// What today offers on the user's day.
///
/// # Errors
/// `BadInput` for a day [`checked_day_info`] refuses; the library's own
/// errors.
pub fn today(lib: &Library, day: &DayInput) -> Result<Today, CommandError> {
    Ok(lib.today(&checked_day_info(lib, day)?)?)
}

/// As [`today`], leaving out the prompts in `out`: answered, the answers
/// not yet written.
///
/// # Errors
/// As [`today`].
pub fn today_leaving_out<S: BuildHasher>(
    lib: &Library,
    day: &DayInput,
    out: &HashSet<PromptRef, S>,
) -> Result<Today, CommandError> {
    let mut today = today(lib, day)?;
    let mut fewer: HashMap<DeckId, u32> = HashMap::new();
    for prompt in today.offered.iter().filter(|p| out.contains(p)) {
        if let Some(card) = lib.card(prompt.card)? {
            *fewer.entry(card.deck).or_default() += 1;
        }
    }
    today.offered.retain(|p| !out.contains(p));
    today.early.retain(|p| !out.contains(p));
    for (deck, count) in &mut today.by_deck {
        *count = count.saturating_sub(fewer.get(deck).copied().unwrap_or(0));
    }
    today.by_deck.retain(|(_, count)| *count > 0);
    Ok(today)
}

/// `day`, when it starts within [`DAY_WINDOW_MS`] of the library's clock,
/// lasts 20 to 28 hours and has a date in years 1 to 9999.
fn checked_day_info(lib: &Library, day: &DayInput) -> Result<DayInfo, CommandError> {
    let info = DayInfo {
        day_start_ms: checked_day(lib, day.day_start)?,
        next_day_start_ms: day.next_day_start,
        local_day: day.local_day,
    };
    info.date().map_err(|e| CommandError::BadInput { message: e.to_string() })?;
    Ok(info)
}

fn checked_day(lib: &Library, day_start: i64) -> Result<i64, CommandError> {
    if day_start.abs_diff(lib.now_ms()) > DAY_WINDOW_MS.unsigned_abs() {
        return Err(CommandError::BadInput { message: format!("the day can't start at {day_start}") });
    }
    Ok(day_start)
}

fn scope(input: &ScopeInput) -> Result<Scope, CommandError> {
    Ok(match input {
        ScopeInput::All => Scope::All,
        ScopeInput::Deck { deck } => Scope::Deck(deck_id(deck)?),
    })
}

pub(crate) fn prompt_ref(input: &PromptInput) -> Result<PromptRef, CommandError> {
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
