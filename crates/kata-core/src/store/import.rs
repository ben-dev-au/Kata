// SPDX-License-Identifier: AGPL-3.0-or-later
//! Importing: a batch of cards from a file, with their answers, written in
//! one go, and the marks that let the same file come in again.

use std::collections::hash_map::Entry;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use rusqlite::{OptionalExtension, params};
use uuid::Uuid;

use super::Library;
use super::apply::{DECK_IS_LIVE, Table};
use super::codec::{card_field_value, grade_from_rating, kind_from_text, list_from_json};
use super::media::without_names;
use crate::error::{CoreError, Result};
use crate::event::{CardField, CollectionField, DeckField, EntityRef, Op, Review, SourceMark};
use crate::ids::{CardId, CollectionId, DeckId, PromptKey, PromptRef};
use crate::model::{CardKind, Grade, NewCard, StudyMode};
use crate::prompts::prompt_keys;

/// Undone answers a card, beyond which [`Library::undone_held`] asks card
/// by card rather than reading every undone answer.
const UNDONE_PER_CARD: i64 = 4;

/// SQL: the undone review `r` has no copy (same card, prompt and time)
/// that isn't undone. Found by time, which few answers share.
const ONLY_UNDONE: &str = "NOT EXISTS (
    SELECT 1 FROM reviews o INDEXED BY reviews_by_time
    WHERE o.card = r.card AND o.key = r.key AND o.at = r.at
      AND NOT EXISTS (SELECT 1 FROM retracted u WHERE u.device = o.device AND u.seq = o.seq))";

/// The longest source id a card keeps, in bytes.
pub const MAX_SOURCE_ID_BYTES: usize = 200;

/// The card fields a person edits; a later clock on any of them than on
/// the source mark means the card was edited since it took the file's.
const CONTENT_FIELDS: &str = "'kind', 'front', 'back', 'extra', 'tags', 'choices'";

/// Whether the files a batch's cards link to are stored, or only planned:
/// their names come from their bytes, so aren't known before.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Files {
    Stored,
    Planned,
}

/// Where a batch's new cards go.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ImportCollection {
    /// A collection made for the file, numbered (" 2") if the name is taken.
    New(String),
    /// One made by an earlier batch, or the one matched cards are in.
    Existing(CollectionId),
    /// None: new cards go to decks in no collection.
    Nowhere,
}

impl From<Option<CollectionId>> for ImportCollection {
    fn from(id: Option<CollectionId>) -> Self {
        id.map_or(Self::Nowhere, Self::Existing)
    }
}

/// An archived collection or deck an import adds to or updates, which it
/// puts back from Archived.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PutBack {
    pub what: EntityRef,
    pub name: String,
}

/// Cards from a file, written in one transaction.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ImportBatch {
    pub collection: ImportCollection,
    pub cards: Vec<ImportCard>,
    /// When the import began: an answer dated after it is moved back to it.
    pub started_ms: i64,
}

/// One card from a file.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ImportCard {
    /// The library's card from the same source, if there is one.
    pub matched: Option<CardId>,
    /// A matched card takes the file's fields (and source mark) only when
    /// set; its new answers come in either way.
    pub take_fields: bool,
    /// A matched card edited here since it last took the file's keeps the
    /// edit instead, as decided when the batch is written: an edit made
    /// after the plan was built is kept too (Update).
    pub keep_edits: bool,
    /// The deck path, top first, for a new card. A matched card stays put.
    pub deck: Vec<String>,
    /// The first of the decks on that path, top first, as they were found
    /// here: a new card goes to these whatever they are called or wherever
    /// they are by then. Those after them are found by name, or made.
    pub here: Vec<DeckId>,
    pub new: NewCard,
    /// Where it came from; none for text, which has no ids to match by.
    pub source: Option<SourceMark>,
    /// When the source made it, kept for a new card only.
    pub added: Option<i64>,
    /// For a new card only.
    pub suspended: bool,
    /// For a matched picture card, only those to take ([`SourceState::to_take`]).
    pub reviews: Vec<ImportReview>,
}

/// The collections and decks an import's cards go through, each once,
/// decks after those they are in.
#[derive(Default)]
struct Ways {
    collections: Vec<EntityRef>,
    decks: Vec<EntityRef>,
    seen: HashSet<EntityRef>,
}

impl Ways {
    fn add_collection(&mut self, id: CollectionId) {
        let what = EntityRef::Collection(id);
        if self.seen.insert(what) {
            self.collections.push(what);
        }
    }
}

/// A deck's path: the names on it, top first, and those decks.
type Way = (Arc<[String]>, Arc<[DeckId]>);

/// The decks an import's new cards go to, kept from one batch to the next:
/// moving or renaming one meanwhile doesn't part its cards.
#[derive(Default, Debug)]
pub struct FileDecks {
    /// Those found or made, by the last of the card's [`ImportCard::here`],
    /// then the path from the top.
    at: HashMap<Option<DeckId>, HashMap<Vec<String>, DeckId>>,
    /// Those made, by the deck they were made in and their name.
    made: HashMap<(Option<DeckId>, String), DeckId>,
    /// Those that took a card.
    took: HashSet<DeckId>,
}

impl FileDecks {
    /// Starts on another collection: its decks are its own, even of the same
    /// names. Those that took a card stay known.
    pub fn next_collection(&mut self) {
        self.at.clear();
        self.made.clear();
    }

    fn get(&self, card: &ImportCard, depth: usize) -> Option<DeckId> {
        self.at.get(&card.here.last().copied())?.get(&card.deck[..depth]).copied()
    }

    /// Whether the import has used `deck`, even one deleted since and brought back.
    fn has(&self, deck: DeckId) -> bool {
        self.took.contains(&deck) || self.at.values().any(|at| at.values().any(|id| *id == deck))
    }

    fn put(&mut self, card: &ImportCard, depth: usize, deck: DeckId) {
        self.at.entry(card.here.last().copied()).or_default().insert(card.deck[..depth].to_vec(), deck);
    }
}

/// One answer from a file, at the source's own time.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ImportReview {
    pub key: PromptKey,
    pub grade: Grade,
    pub at_ms: i64,
    pub duration_ms: u32,
}

/// What a batch wrote.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct BatchReport {
    /// The collection the batch was for, by its id if it was new, for the
    /// next batch; none for a batch in no collection. Decks moved since they
    /// were found may be elsewhere: see [`Library::import_went_to`].
    pub collection: Option<CollectionId>,
    pub added: u32,
    pub updated: u32,
    pub reviews: u32,
    /// Answers dated after the import began, moved back to it.
    pub moved_from_future: u32,
}

/// `name`, or the first of `name 2`, `name 3`... that isn't `taken`.
pub fn free_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let mut free = name.to_string();
    let mut n = 1_u32;
    while taken(&free) {
        n += 1;
        free = format!("{name} {n}");
    }
    free
}

/// What the library holds from one source id.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SourceState {
    pub card: CardId,
    /// The kind of card it is here.
    pub kind: CardKind,
    /// The collection the card's deck sits in, if any.
    pub collection: Option<CollectionId>,
    /// The card's deck, as its path from its top deck; empty if it has none.
    pub path: Arc<[String]>,
    /// The decks on that path themselves, top first.
    pub decks: Arc<[DeckId]>,
    /// The source's version the card last took.
    pub version: i64,
    /// The latest source answer time the card has taken (0 for none).
    pub answers_to: i64,
    /// The question that answer was to, of a card that isn't a picture; the
    /// front where one of both was. None when it was from the future, and so
    /// is held at another time.
    pub answered: Option<PromptKey>,
    /// The card's front and back, where [`Self::answered`] is none: they say
    /// which of the source's fields each was made of. None for a picture.
    pub shows: Option<[String; 2]>,
    /// A content field was edited after the card last took the file's.
    pub edited_since: bool,
    pub deleted: bool,
    pub tags: Vec<String>,
    /// The questions a picture card asks, in order; empty for any other kind.
    pub asks: Vec<PromptKey>,
    /// Answers the card holds only as undone (every copy of that prompt
    /// and time undone, as by a rewind): importing again gives them back.
    pub undone: HashSet<(PromptKey, i64)>,
    /// Every answer a picture card holds; none for any other kind, whose
    /// mark says enough.
    pub held: HeldAnswers,
}

impl SourceState {
    /// Those of `answers`, all the source holds of the card, to take: past
    /// the mark, held only as undone, or not held by a picture card.
    #[must_use]
    pub fn to_take(&self, answers: &[ImportReview]) -> Vec<ImportReview> {
        let is_picture = self.kind == CardKind::Picture;
        let lacked = if is_picture { self.held.lacked(answers, self.answers_to) } else { HashSet::new() };
        let is_new = |r: &&ImportReview| {
            let at = (r.key, r.at_ms);
            self.undone.contains(&at)
                || if is_picture { lacked.contains(&at) } else { r.at_ms > self.answers_to }
        };
        answers.iter().filter(is_new).copied().collect()
    }
}

/// The answers a card holds, to tell a source's from them.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct HeldAnswers {
    times: HashSet<(PromptKey, i64)>,
    /// When each answer of a question, grade and length was given.
    alike: HashMap<(PromptKey, Grade, u32), Vec<i64>>,
}

impl HeldAnswers {
    fn add(&mut self, held: &ImportReview) {
        self.times.insert((held.key, held.at_ms));
        self.alike.entry((held.key, held.grade, held.duration_ms)).or_default().push(held.at_ms);
    }

    /// Whether an answer to `key` given at `at_ms` is held at that time.
    #[must_use]
    pub fn has(&self, key: PromptKey, at_ms: i64) -> bool {
        self.times.contains(&(key, at_ms))
    }

    /// How many of `answers`, all the source holds of the card, are held,
    /// at their own time or moved back from the future; `mark` is the
    /// source's own time for the last taken.
    #[must_use]
    pub fn held_of(&self, answers: &[ImportReview], mark: i64) -> usize {
        let lacked = self.lacked(answers, mark);
        answers.iter().filter(|r| !lacked.contains(&(r.key, r.at_ms))).count()
    }

    /// Which of `answers`, all the source holds of the card, aren't held.
    /// One from the future was moved back to the import that brought it: an
    /// answer held at a time the source has none stands for the latest of
    /// its grade and length after it. Only up to `mark`, the source's own
    /// time for the last taken: any past it never came in.
    fn lacked(&self, answers: &[ImportReview], mark: i64) -> HashSet<(PromptKey, i64)> {
        let given: HashSet<(PromptKey, i64)> = answers.iter().map(|r| (r.key, r.at_ms)).collect();
        let mut lacked: HashSet<(PromptKey, i64)> = given.difference(&self.times).copied().collect();
        let mut latest_first: Vec<&ImportReview> =
            answers.iter().filter(|r| r.at_ms <= mark && lacked.contains(&(r.key, r.at_ms))).collect();
        latest_first.sort_by_key(|r| std::cmp::Reverse(r.at_ms));
        let mut moved: HashMap<(PromptKey, Grade, u32), Vec<i64>> = HashMap::new();
        for r in latest_first {
            let alike = (r.key, r.grade, r.duration_ms);
            let moved = moved.entry(alike).or_insert_with(|| {
                let held = self.alike.get(&alike).into_iter().flatten().copied();
                let mut moved: Vec<i64> = held.filter(|&at| !given.contains(&(r.key, at))).collect();
                moved.sort_unstable();
                moved
            });
            // One held since stands for neither this nor any before it.
            while moved.last().is_some_and(|&at| at >= r.at_ms) {
                moved.pop();
            }
            if moved.pop().is_some() {
                lacked.remove(&(r.key, r.at_ms));
            }
        }
        lacked
    }
}

impl Library {
    /// Writes a batch of cards from a file in one transaction: nothing is
    /// kept if any part fails. New cards go to the deck their plan found
    /// ([`ImportCard::here`]), wherever it is, else to the one at their path in
    /// the batch's collection, made (parents first) if missing. In no
    /// collection, a top deck of its name that holds other cards isn't it, and
    /// one is made beside it. A matched card
    /// takes the file's fields only when `take_fields` is set (and, with
    /// `keep_edits`, it has no edit since), and one that is deleted is never
    /// written. Answers given twice, or at or before a card's mark, are
    /// skipped, except one the card holds only as undone, which is given
    /// again (a rewind past the import that brought it), and any a picture
    /// card doesn't hold: its questions may come from several files, each
    /// answered up to its own time. The rest keep their own times, except
    /// those after `started_ms`, which move back to it in order.
    ///
    /// # Errors
    /// `InvalidInput` for a source id that is empty or over 200 bytes, a
    /// new card with no deck, or a deck path over [`crate::MAX_DECK_LEVELS`]; `NotFound` for a matched card or collection
    /// that doesn't exist; `FieldTooLarge` past 256 KB.
    pub fn import_batch(&mut self, batch: &ImportBatch) -> Result<BatchReport> {
        self.import_next(batch, &mut FileDecks::default())
    }

    /// As [`Library::import_batch`], for one of an import's batches: `decks`
    /// holds where the earlier ones put their cards. Call
    /// [`FileDecks::next_collection`] before the first batch for another
    /// collection. After an error `decks` is no longer good.
    ///
    /// # Errors
    /// As [`Library::import_batch`].
    pub fn import_next(&mut self, batch: &ImportBatch, decks: &mut FileDecks) -> Result<BatchReport> {
        for c in &batch.cards {
            if c.source.as_ref().is_some_and(|s| s.id.is_empty() || s.id.len() > MAX_SOURCE_ID_BYTES) {
                return Err(CoreError::InvalidInput(format!(
                    "a source id must be 1 to {MAX_SOURCE_ID_BYTES} bytes"
                )));
            }
            if c.matched.is_none() && c.deck.is_empty() {
                return Err(CoreError::InvalidInput("a new card needs a deck".into()));
            }
            if c.deck.len() > crate::MAX_DECK_LEVELS {
                return Err(CoreError::InvalidInput(format!(
                    "a deck path may have at most {} levels",
                    crate::MAX_DECK_LEVELS
                )));
            }
        }
        self.in_write(|lib| lib.import_within(batch, decks))
    }

    /// Every card whose source id starts with `prefix`, deleted ones
    /// included, by source id; where two share one, a live card before a
    /// deleted one, then the lowest card id.
    /// A card's collection is given only while that collection is live, so
    /// a file whose collection was deleted comes in to none.
    ///
    /// # Errors
    /// Database errors.
    pub fn sources(&self, prefix: &str) -> Result<HashMap<String, SourceState>> {
        // The last column is a picture's front, after a `p`, the question
        // answered last, after a `k`, or else the front and back, after an `s`.
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT c.id, col.id, c.source, c.source_version, c.source_answers, c.live, {}, d.id, c.kind, c.tags,
                    coalesce(CASE c.kind WHEN 'picture' THEN 'p' || c.front ELSE
                      (SELECT 'k' || max(r.key) FROM reviews r INDEXED BY reviews_by_prompt
                       WHERE r.at = c.source_answers AND r.card = c.id) END, 's' || c.front || char(0) || c.back)
             FROM cards c INDEXED BY cards_by_source LEFT JOIN decks d ON d.id = c.deck
                  LEFT JOIN collections col ON col.id = d.tree_collection AND col.live = 1
             WHERE c.source >= ?1 AND c.source < ?2
             ORDER BY c.live DESC, c.id",
            edited_since_sql("c.id")
        ))?;
        let mut found: HashMap<String, SourceState> = HashMap::new();
        let mut ways: HashMap<Uuid, Way> = HashMap::new();
        let rows = stmt.query_map(params![prefix, format!("{prefix}\u{10FFFF}")], |r| {
            Ok((
                r.get::<_, String>(2)?,
                SourceState {
                    card: CardId::from_uuid(r.get(0)?),
                    kind: CardKind::Basic,
                    collection: r.get::<_, Option<Uuid>>(1)?.map(CollectionId::from_uuid),
                    version: r.get::<_, Option<i64>>(3)?.unwrap_or(0),
                    answers_to: r.get::<_, Option<i64>>(4)?.unwrap_or(0),
                    answered: None,
                    shows: None,
                    deleted: !r.get::<_, bool>(5)?,
                    edited_since: r.get(6)?,
                    tags: Vec::new(),
                    asks: Vec::new(),
                    undone: HashSet::new(),
                    held: HeldAnswers::default(),
                    path: Arc::default(),
                    decks: Arc::default(),
                },
                r.get::<_, Option<Uuid>>(7)?,
                r.get::<_, Option<String>>(8)?,
                r.get::<_, Option<String>>(9)?,
                r.get::<_, Option<String>>(10)?,
            ))
        })?;
        for row in rows {
            let (source, mut state, deck, kind, tags, shown_or_key) = row?;
            state.kind = kind.as_deref().map_or(Ok(CardKind::Basic), kind_from_text)?;
            match shown_or_key.as_deref().and_then(|text| text.split_at_checked(1)) {
                Some(("k", key)) => state.answered = key.parse().ok(),
                Some(("p", front)) => state.asks = prompt_keys(CardKind::Picture, front),
                Some((_, sides)) => {
                    state.shows = sides.split_once('\0').map(|(front, back)| [front.into(), back.into()]);
                }
                None => {}
            }
            state.tags = tags.as_deref().map_or(Ok(Vec::new()), list_from_json)?;
            if let Some(deck) = deck {
                let (path, decks) = match ways.entry(deck) {
                    Entry::Occupied(known) => known.into_mut(),
                    Entry::Vacant(new) => new.insert(self.way_to(DeckId::from_uuid(deck))?),
                };
                (state.path, state.decks) = (Arc::clone(path), Arc::clone(decks));
            }
            if state.kind == CardKind::Picture && state.answers_to > 0 {
                state.held = self.answers_held(state.card)?;
            }
            found.entry(source).or_insert(state);
        }
        if self.any_undone()? {
            let mut stmt = self.conn.prepare_cached(&format!(
                "SELECT c.source, c.id, r.key, r.at
                 FROM retracted t CROSS JOIN reviews r ON r.device = t.device AND r.seq = t.seq
                      CROSS JOIN cards c ON c.id = r.card
                 WHERE c.source >= ?1 AND c.source < ?2 AND {ONLY_UNDONE}"
            ))?;
            let rows = stmt.query_map(params![prefix, format!("{prefix}\u{10FFFF}")], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Uuid>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            })?;
            for row in rows {
                let (source, card, key, at) = row?;
                let (Some(state), Ok(key)) = (found.get_mut(&source), key.parse::<PromptKey>()) else {
                    continue;
                };
                if state.card.as_uuid() == card {
                    state.undone.insert((key, at));
                }
            }
        }
        Ok(found)
    }

    fn import_within(&mut self, batch: &ImportBatch, decks: &mut FileDecks) -> Result<BatchReport> {
        let mut ops = Vec::new();
        self.forget_deleted(decks)?;
        let collection = match &batch.collection {
            ImportCollection::Existing(id) => {
                self.require_live(Table::Collections, id.as_uuid(), "collection")?;
                Some(*id)
            }
            ImportCollection::Nowhere => None,
            ImportCollection::New(name) => {
                let id = CollectionId::new();
                let name = self.free_collection_name(name)?;
                ops.push(Op::SetCollection { id, fields: vec![CollectionField::Name(name)] });
                Some(id)
            }
        };
        // What the file adds to or updates comes back from Archived, as the plan said.
        for back in self.puts_back(&batch.collection, &batch.cards, Files::Stored, decks)? {
            ops.push(match back.what {
                EntityRef::Collection(id) => {
                    Op::SetCollection { id, fields: vec![CollectionField::Archived(false)] }
                }
                EntityRef::Deck(id) => Op::SetDeck { id, fields: vec![DeckField::Archived(false)] },
                EntityRef::Card(_) => continue,
            });
        }
        let mut report = BatchReport { collection, added: 0, updated: 0, reviews: 0, moved_from_future: 0 };
        // Every answer the batch takes, with its card, sorted by the
        // source's own time below so those moved back keep their order.
        let mut answers: Vec<(CardId, ImportReview, bool)> = Vec::new();
        let undone = self.undone_held(&batch.cards)?;
        for c in &batch.cards {
            let (id, mark, mut fields) = if let Some(id) = c.matched {
                let (live, mark) = self.matched_state(id)?;
                if !live {
                    continue;
                }
                let mut fields = Vec::new();
                if self.takes_fields(c, id, Files::Stored)? {
                    fields = content(&c.new);
                    fields.extend(c.source.clone().map(CardField::Source));
                    report.updated += 1;
                }
                (id, mark, fields)
            } else {
                let deck = self.import_deck(&mut ops, decks, collection, c)?;
                let mut fields = vec![CardField::Deck(deck)];
                fields.extend(content(&c.new));
                fields.extend([CardField::Suspended(c.suspended), CardField::Choices(Vec::new())]);
                fields.extend(c.source.clone().map(CardField::Source));
                fields.extend(c.added.map(CardField::Added));
                report.added += 1;
                (CardId::new(), None, fields)
            };
            let undone = undone.get(&id);
            let held = self.held_past(c, mark)?;
            let mut seen = HashSet::new();
            let mut latest = mark;
            for r in &c.reviews {
                if !seen.insert((r.key, r.at_ms)) {
                    continue;
                }
                if mark.is_some_and(|m| r.at_ms <= m) && held.as_ref().is_none_or(|h| h.has(r.key, r.at_ms)) {
                    // Taken before: given again only if every copy here is
                    // undone (a rewind past the import that brought it).
                    if undone.is_some_and(|u| u.contains(&(r.key, r.at_ms))) {
                        answers.push((id, *r, true));
                    }
                    continue;
                }
                latest = Some(latest.map_or(r.at_ms, |l| l.max(r.at_ms)));
                answers.push((id, *r, false));
            }
            if let Some(latest) = latest.filter(|&l| Some(l) != mark) {
                fields.push(CardField::SourceAnswers(latest));
            }
            if !fields.is_empty() {
                ops.push(Op::SetCard { id, fields });
            }
        }
        answers.sort_by_key(|(_, r, _)| r.at_ms);
        for (card, r, given_back) in answers {
            // One given back keeps the time it was first stored at.
            let reviewed_at_ms = if r.at_ms > batch.started_ms && !given_back {
                // Each a millisecond after the last moved, in their own order.
                let at = batch.started_ms.saturating_add(i64::from(report.moved_from_future));
                report.moved_from_future += 1;
                at
            } else {
                r.at_ms
            };
            ops.push(Op::Review(Review {
                prompt: PromptRef { card, key: r.key },
                grade: r.grade,
                mode: StudyMode::Flip,
                reviewed_at_ms,
                duration_ms: r.duration_ms,
            }));
            report.reviews += 1;
        }
        self.commit_whole(ops)?;
        Ok(report)
    }

    /// Whether any answer in the library is undone: when none is, nothing
    /// can be given back and the lookups below are skipped.
    fn any_undone(&self) -> Result<bool> {
        Ok(self
            .conn
            .prepare_cached("SELECT EXISTS (SELECT 1 FROM retracted)")?
            .query_row([], |r| r.get(0))?)
    }

    /// The answers each matched card in `cards` holds only as undone, for
    /// those that bring an answer at or before their mark: none at all when
    /// nothing is undone. Reads the undone answers once when they are few
    /// beside the cards asked about, else asks card by card.
    fn undone_held<'a>(
        &self,
        cards: impl IntoIterator<Item = &'a ImportCard>,
    ) -> Result<HashMap<CardId, HashSet<(PromptKey, i64)>>> {
        let mut held: HashMap<CardId, HashSet<(PromptKey, i64)>> = HashMap::new();
        if !self.any_undone()? {
            return Ok(held);
        }
        let mut asked = HashSet::new();
        for c in cards {
            let Some(card) = c.matched else { continue };
            let (_, mark) = self.matched_state(card)?;
            if mark.is_some_and(|m| c.reviews.iter().any(|r| r.at_ms <= m)) {
                asked.insert(card);
            }
        }
        if asked.is_empty() {
            return Ok(held);
        }
        // Each card holds tens of answers: past a few undone ones a card,
        // reading them all costs more than asking card by card.
        let few = i64::try_from(asked.len()).unwrap_or(i64::MAX).saturating_mul(UNDONE_PER_CARD);
        let undone: i64 = self
            .conn
            .prepare_cached("SELECT COUNT(*) FROM (SELECT 1 FROM retracted LIMIT ?1)")?
            .query_row(params![few], |r| r.get(0))?;
        let mut add = |card: Uuid, key: String, at: i64| {
            let card = CardId::from_uuid(card);
            if let (true, Ok(key)) = (asked.contains(&card), key.parse::<PromptKey>()) {
                held.entry(card).or_default().insert((key, at));
            }
        };
        if undone < few {
            let mut stmt = self.conn.prepare_cached(&format!(
                "SELECT r.card, r.key, r.at
                 FROM retracted t CROSS JOIN reviews r ON r.device = t.device AND r.seq = t.seq
                 WHERE {ONLY_UNDONE}"
            ))?;
            for row in stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))? {
                let (card, key, at) = row?;
                add(card, key, at);
            }
        } else {
            let mut stmt = self.conn.prepare_cached(&format!(
                "SELECT r.card, r.key, r.at FROM reviews r INDEXED BY reviews_by_prompt
                     JOIN retracted t ON t.device = r.device AND t.seq = r.seq
                 WHERE r.card = ?1 AND {ONLY_UNDONE}"
            ))?;
            for &card in &asked.clone() {
                for row in
                    stmt.query_map(params![card.as_uuid()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                {
                    let (card, key, at) = row?;
                    add(card, key, at);
                }
            }
        }
        Ok(held)
    }

    /// Every answer a card holds, undone ones too.
    fn answers_held(&self, card: CardId) -> Result<HeldAnswers> {
        let mut stmt =
            self.conn.prepare_cached("SELECT key, grade, at, duration FROM reviews WHERE card = ?1")?;
        let mut rows = stmt.query(params![card.as_uuid()])?;
        let mut held = HeldAnswers::default();
        while let Some(row) = rows.next()? {
            let Ok(key) = row.get::<_, String>(0)?.parse() else { continue };
            let grade = grade_from_rating(row.get(1)?)?;
            held.add(&ImportReview { key, grade, at_ms: row.get(2)?, duration_ms: row.get(3)? });
        }
        Ok(held)
    }

    /// The answers a matched picture card holds, if `c` brings any at or
    /// before its `mark`; none for another kind, which goes by its mark.
    fn held_past(&self, c: &ImportCard, mark: Option<i64>) -> Result<Option<HeldAnswers>> {
        let (Some(card), Some(mark)) = (c.matched, mark) else { return Ok(None) };
        if !c.reviews.iter().any(|r| r.at_ms <= mark) {
            return Ok(None);
        }
        let kind: Option<String> = self
            .conn
            .prepare_cached("SELECT kind FROM cards WHERE id = ?1")?
            .query_row(params![card.as_uuid()], |r| r.get(0))?;
        let is_picture = kind.as_deref().map(kind_from_text).transpose()? == Some(CardKind::Picture);
        is_picture.then(|| self.answers_held(card)).transpose()
    }

    /// Whether a matched card is live, and its source answer mark.
    fn matched_state(&self, id: CardId) -> Result<(bool, Option<i64>)> {
        self.conn
            .prepare_cached("SELECT live, source_answers FROM cards WHERE id = ?1")?
            .query_row(params![id.as_uuid()], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?
            .ok_or_else(|| CoreError::NotFound(format!("card {id}")))
    }

    /// Whether a content field of the card was set after its source mark,
    /// as `sources` reads it, now, inside the batch's transaction.
    fn edited_since_import(&self, id: CardId) -> Result<bool> {
        Ok(self
            .conn
            .prepare_cached(&format!("SELECT {}", edited_since_sql("?1")))?
            .query_row(params![id.as_uuid()], |r| r.get(0))?)
    }

    /// Whether matched card `id` takes the file's fields: asked to, and,
    /// with `keep_edits`, not edited here since it last took them. One that
    /// holds just what the file gives takes nothing, so reading a whole file
    /// again writes, and syncs, only the cards that differ.
    fn takes_fields(&self, c: &ImportCard, id: CardId, files: Files) -> Result<bool> {
        if !c.take_fields {
            return Ok(false);
        }
        if self.edited_since_import(id)? {
            return Ok(!c.keep_edits);
        }
        Ok(!self.holds(c, id, files)?)
    }

    /// Whether card `id` has the file's content, from the same version of
    /// its source.
    fn holds(&self, c: &ImportCard, id: CardId, files: Files) -> Result<bool> {
        let values = content(&c.new).iter().map(card_field_value).collect::<Result<Vec<_>>>()?;
        let version = c.source.as_ref().map(|s| s.version);
        let here: Option<[String; 3]> = self
            .conn
            .prepare_cached(
                "SELECT front, back, extra FROM cards
                 WHERE kind IS ?1 AND tags IS ?2 AND source_version IS ?3 AND id = ?4",
            )?
            .query_row(params![values[0], values[4], version, id.as_uuid()], |r| {
                Ok([r.get(0)?, r.get(1)?, r.get(2)?])
            })
            .optional()?;
        let Some(here) = here else { return Ok(false) };
        let given = [&c.new.front, &c.new.back, &c.new.extra];
        Ok(here.iter().zip(given).all(|(here, given)| match files {
            Files::Stored => here == given,
            Files::Planned => here == given || without_names(here) == without_names(given),
        }))
    }

    /// `name`, or `name 2`, `name 3`... if a live collection has it.
    fn free_collection_name(&self, name: &str) -> Result<String> {
        let taken: HashSet<String> = self
            .conn
            .prepare_cached("SELECT name FROM collections WHERE live = 1")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(free_name(name, |candidate| taken.contains(candidate)))
    }

    /// The deck a new card goes to: the one known furthest down its path,
    /// wherever it is now, then those below it by name, or new ones. With none
    /// known, the path starts at the top of `collection`, or in none.
    fn import_deck(
        &self,
        ops: &mut Vec<Op>,
        decks: &mut FileDecks,
        collection: Option<CollectionId>,
        card: &ImportCard,
    ) -> Result<DeckId> {
        let (known, mut deepest) = self.import_deck_known(decks, card)?;
        if let Some(id) = deepest {
            decks.put(card, known, id);
        }
        for depth in known + 1..=card.deck.len() {
            let parent = deepest;
            let id = if let Some(id) = self.import_deck_named(decks, collection, parent, card, depth)? {
                id
            } else {
                let id = DeckId::new();
                let name = &card.deck[depth - 1];
                let mut fields = vec![DeckField::Name(name.clone()), DeckField::Collection(collection)];
                fields.extend(parent.map(|p| DeckField::Parent(Some(p))));
                ops.push(Op::SetDeck { id, fields });
                decks.made.insert((parent, name.clone()), id);
                id
            };
            decks.put(card, depth, id);
            deepest = Some(id);
        }
        let deck = deepest.ok_or_else(|| CoreError::InvalidInput("a new card needs a deck".into()))?;
        decks.took.insert(deck);
        Ok(deck)
    }

    /// The deck furthest down a new card's path that the import has used or
    /// its plan found, and how far down it is. Those above it on the path
    /// don't matter: it may have left them, and they may be gone.
    fn import_deck_known(&self, decks: &FileDecks, card: &ImportCard) -> Result<(usize, Option<DeckId>)> {
        for depth in (1..=card.deck.len()).rev() {
            if let Some(id) = decks.get(card, depth) {
                return Ok((depth, Some(id)));
            }
            if let Some(&id) = card.here.get(depth - 1)
                && self.live(Table::Decks, id.as_uuid())?
            {
                return Ok((depth, Some(id)));
            }
        }
        Ok((0, None))
    }

    /// The deck in `parent`, or at the top of `collection`, that has the name
    /// at `depth` on a new card's path.
    fn import_deck_named(
        &self,
        decks: &FileDecks,
        collection: Option<CollectionId>,
        parent: Option<DeckId>,
        card: &ImportCard,
        depth: usize,
    ) -> Result<Option<DeckId>> {
        let name = &card.deck[depth - 1];
        if let Some(&id) = decks.made.get(&(parent, name.clone())) {
            return Ok(Some(id));
        }
        if parent.is_none() && collection.is_none() && !card.here.is_empty() {
            // The plan's own deck is gone: another of its name in no
            // collection holds other cards.
            return Ok(None);
        }
        // A deck whose collection was deleted is in none, and one in a
        // parent is wherever the parent is.
        let found: Option<Uuid> = self
            .conn
            .prepare_cached(&format!(
                "SELECT d.id FROM decks d
                      LEFT JOIN collections col ON col.id = d.tree_collection AND col.live = 1
                 WHERE d.tree_parent IS ?2 AND (?2 IS NOT NULL OR col.id IS ?1) AND d.name = ?3
                       AND {DECK_IS_LIVE}
                 ORDER BY d.id LIMIT 1"
            ))?
            .query_row(params![collection.map(|c| c.as_uuid()), parent.map(|p| p.as_uuid()), name], |r| {
                r.get(0)
            })
            .optional()?;
        let Some(found) = found.map(DeckId::from_uuid) else { return Ok(None) };
        // In no collection, one with cards the import didn't put there is
        // another's: it came, or took the name of one deleted, meanwhile.
        if parent.is_none()
            && collection.is_none()
            && !decks.has(found)
            && self.live_cards_in(&self.live_subtree(found.as_uuid())?)? > 0
        {
            return Ok(None);
        }
        Ok(Some(found))
    }

    /// The collections now holding the decks that took an import's new
    /// cards, none for a deck in no collection. Decks deleted since are left out.
    ///
    /// # Errors
    /// Database errors.
    pub fn import_went_to(&self, decks: &FileDecks) -> Result<BTreeSet<Option<CollectionId>>> {
        let mut into = BTreeSet::new();
        for &deck in &decks.took {
            if !self.live(Table::Decks, deck.as_uuid())? {
                continue;
            }
            into.insert(match self.home_of(deck)? {
                Some(home) if self.live(Table::Collections, home.as_uuid())? => Some(home),
                _ => None,
            });
        }
        Ok(into)
    }

    /// Leaves out the decks deleted since an earlier batch, so no more cards
    /// go to them.
    fn forget_deleted(&self, decks: &mut FileDecks) -> Result<()> {
        let mut gone = HashSet::new();
        for id in decks.at.values().flat_map(HashMap::values) {
            if !self.live(Table::Decks, id.as_uuid())? {
                gone.insert(*id);
            }
        }
        decks.at.values_mut().for_each(|at| at.retain(|_, id| !gone.contains(id)));
        decks.made.retain(|_, id| !gone.contains(id));
        Ok(())
    }

    /// The archived collections and decks importing `cards` into
    /// `collection` adds to or updates, collections first, then decks top
    /// first, each once. A new card restores the deck it goes to, those that
    /// deck is in and their collection, or `collection` when its decks are all
    /// new; a matched card the file changes (its fields,
    /// answers past its mark, those a picture card doesn't hold, or answers it
    /// holds only as undone, which come back) restores its own collection and each archived
    /// deck holding it, wherever it is. A matched card with nothing new,
    /// or keeping its own edit, restores nothing. The import puts each back.
    ///
    /// Asked before the cards' files are stored: any stored file's name in
    /// their text stands for the one the card here has in its place.
    ///
    /// # Errors
    /// Database errors.
    pub fn import_puts_back<'a>(
        &self,
        collection: &ImportCollection,
        cards: impl IntoIterator<Item = &'a ImportCard>,
    ) -> Result<Vec<PutBack>> {
        self.puts_back(collection, cards, Files::Planned, &FileDecks::default())
    }

    fn puts_back<'a>(
        &self,
        collection: &ImportCollection,
        cards: impl IntoIterator<Item = &'a ImportCard>,
        files: Files,
        used: &FileDecks,
    ) -> Result<Vec<PutBack>> {
        // A new collection holds nothing archived, nor do the decks made in it.
        let into = match *collection {
            ImportCollection::Existing(id) => Some(Some(id)),
            ImportCollection::Nowhere => Some(None),
            ImportCollection::New(_) => None,
        };
        let mut ways = Ways::default();
        let mut paths = HashSet::new();
        let cards: Vec<&ImportCard> = cards.into_iter().collect();
        let undone = self.undone_held(cards.iter().copied())?;
        for c in cards {
            if let Some(card) = c.matched {
                let (live, mark) = self.matched_state(card)?;
                let held = self.held_past(c, mark)?;
                let changes = self.takes_fields(c, card, files)?
                    || c.reviews.iter().any(|r| {
                        mark.is_none_or(|m| r.at_ms > m)
                            || held.as_ref().is_some_and(|h| !h.has(r.key, r.at_ms))
                    })
                    || undone.get(&card).is_some_and(|u| {
                        c.reviews
                            .iter()
                            .any(|r| mark.is_some_and(|m| r.at_ms <= m) && u.contains(&(r.key, r.at_ms)))
                    });
                if !(live && changes) {
                    continue;
                }
                if let Some(deck) = self.deck_of(card)? {
                    self.add_way(&mut ways, deck)?;
                }
            } else if paths.insert((&c.deck, &c.here)) {
                let (known, mut deepest) = self.import_deck_known(used, c)?;
                // Below it, or with none, by name: a collection to be made has none yet.
                if let Some(into) = into {
                    for depth in known + 1..=c.deck.len() {
                        let Some(deck) = self.import_deck_named(used, into, deepest, c, depth)? else {
                            break;
                        };
                        deepest = Some(deck);
                    }
                }
                if let Some(deck) = deepest {
                    self.add_way(&mut ways, deck)?;
                } else if let Some(into) = into.flatten() {
                    ways.add_collection(into);
                }
            }
        }
        let mut found = Vec::new();
        for what in ways.collections.into_iter().chain(ways.decks) {
            if self.is_archived(what)? {
                found.push(PutBack { what, name: self.name_of(what)? });
            }
        }
        Ok(found)
    }

    /// Adds `deck`, those it is in and their collection to `ways`.
    fn add_way(&self, ways: &mut Ways, deck: DeckId) -> Result<()> {
        if let Some(home) = self.home_of(deck)? {
            ways.add_collection(home);
        }
        // Up from the deck, stopping at one already walked: those above it are counted.
        let mut chain = Vec::new();
        let mut at = Some(deck);
        while let Some(d) =
            at.filter(|&d| chain.len() <= crate::MAX_DECK_LEVELS && ways.seen.insert(EntityRef::Deck(d)))
        {
            chain.push(EntityRef::Deck(d));
            at = self.parent_of(d)?;
        }
        ways.decks.extend(chain.into_iter().rev());
        Ok(())
    }

    fn deck_of(&self, card: CardId) -> Result<Option<DeckId>> {
        let deck: Option<Option<Uuid>> = self
            .conn
            .prepare_cached("SELECT deck FROM cards WHERE id = ?1")?
            .query_row(params![card.as_uuid()], |r| r.get(0))
            .optional()?;
        Ok(deck.flatten().map(DeckId::from_uuid))
    }

    /// The collection a deck is in.
    fn home_of(&self, deck: DeckId) -> Result<Option<CollectionId>> {
        let home: Option<Option<Uuid>> = self
            .conn
            .prepare_cached("SELECT tree_collection FROM decks WHERE id = ?1")?
            .query_row(params![deck.as_uuid()], |r| r.get(0))
            .optional()?;
        Ok(home.flatten().map(CollectionId::from_uuid))
    }

    /// The names of a deck and those above it, top first, and those decks.
    fn way_to(&self, deck: DeckId) -> Result<Way> {
        let mut names = Vec::new();
        let mut decks = Vec::new();
        let mut at = Some(deck);
        while let Some(deck) = at.filter(|_| decks.len() < crate::MAX_DECK_LEVELS) {
            names.push(self.name_of(EntityRef::Deck(deck))?);
            decks.push(deck);
            at = self.parent_of(deck)?;
        }
        names.reverse();
        decks.reverse();
        Ok((names.into(), decks.into()))
    }

    fn parent_of(&self, deck: DeckId) -> Result<Option<DeckId>> {
        let parent: Option<Option<Uuid>> = self
            .conn
            .prepare_cached("SELECT tree_parent FROM decks WHERE id = ?1")?
            .query_row(params![deck.as_uuid()], |r| r.get(0))
            .optional()?;
        Ok(parent.flatten().map(DeckId::from_uuid))
    }

    /// Whether it is live, and archived.
    fn is_archived(&self, what: EntityRef) -> Result<bool> {
        let (table, id) = match what {
            EntityRef::Collection(c) => (Table::Collections, c.as_uuid()),
            EntityRef::Deck(d) => (Table::Decks, d.as_uuid()),
            EntityRef::Card(_) => return Ok(false),
        };
        if !self.live(table, id)? {
            return Ok(false);
        }
        let archived: Option<bool> = self
            .conn
            .prepare_cached(&format!("SELECT archived FROM {} WHERE id = ?1", table.name()))?
            .query_row(params![id], |r| r.get(0))
            .optional()?;
        Ok(archived.unwrap_or(false))
    }
}

/// A card's content fields as the file has them, in the order `holds` reads them.
fn content(card: &NewCard) -> Vec<CardField> {
    vec![
        CardField::Kind(card.kind),
        CardField::Front(card.front.clone()),
        CardField::Back(card.back.clone()),
        CardField::Extra(card.extra.clone()),
        CardField::Tags(card.tags.clone()),
    ]
}

/// SQL for whether the card `entity` (a column or parameter) had a content
/// field set after its source mark: an edit made here since it last took
/// the file's fields.
fn edited_since_sql(entity: &str) -> String {
    format!(
        "EXISTS (SELECT 1 FROM field_clocks f
                 WHERE f.entity = {entity} AND f.field IN ({CONTENT_FIELDS})
                   AND f.hlc > (SELECT s.hlc FROM field_clocks s
                                WHERE s.entity = {entity} AND s.field = 'source'))"
    )
}
