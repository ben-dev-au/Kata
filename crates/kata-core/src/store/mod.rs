// SPDX-License-Identifier: AGPL-3.0-or-later
//! The library: a SQLite database holding one device's copy of everything.
//!
//! Every command is one transaction. It ticks the hybrid logical clock, writes
//! one event per change to the log, and applies the event to the typed tables
//! through the same path remote events take.

mod apply;
mod bulk;
mod catching_up;
mod codec;
mod drafts;
mod edit;
mod export;
pub(crate) mod fold;
mod import;
mod matching;
pub mod media;
mod order;
mod organise;
mod queries;
mod render;
mod rewind;
mod schema;
mod search;
mod settings;
mod several;
mod snapshot;
mod state;
mod stats;
mod study;
mod sync_counts;
mod times;
mod today;
mod tree;
mod unused_media;

use std::cell::RefCell;
use std::collections::{BTreeSet, HashSet};
use std::ops::ControlFlow;
use std::path::Path;
use std::time::Duration;

use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use self::apply::{DECK_IS_LIVE, Pending, Table, apply_event, entity_clock, finish, seq_value, target};
use self::codec::{card_field_value, collection_field_value, deck_field_value, hlc_key};
use crate::clock::{Hlc, HlcClock, WallClock};
use crate::error::{CoreError, Result};
use crate::event::{
    CardField, CollectionField, DeckField, EntityRef, Event, MAX_CHANGE_BYTES, MAX_FIELD_BYTES, Op, Review,
};
use crate::ids::{CardId, CollectionId, DeckId, DeviceId, EventId, PromptRef};
use crate::model::{Grade, NewCard, StudyMode};
use crate::scheduler::{DEFAULT_RETENTION, PromptSchedule, Scheduler};
use crate::version_vector::VersionVector;

pub use self::drafts::{DraftCounts, KeepCounts, waiting_mark};
pub use self::edit::{CardPreview, EditOutcome, EditStamp, EditableCard};
pub use self::export::EXPORT_FORMAT;
pub use self::fold::lower_text;
pub use self::import::{
    BatchReport, FileDecks, HeldAnswers, ImportBatch, ImportCard, ImportCollection, ImportReview,
    MAX_SOURCE_ID_BYTES, PutBack, SourceState, free_name,
};
pub use self::matching::{CardMatch, MatchField};
pub use self::media::{ImageKind, MEDIA_BYTES};
pub use self::order::{CardSort, SortKey};
pub use self::organise::{Archived, DeleteCounts, Deleted, KEPT_DAYS};
pub use self::queries::{CardDetail, CardRow, CollectionSummary, DeckSummary, PromptView, Scope};
pub use self::render::{FieldReport, RenderLog, RenderedField};
pub use self::rewind::{REWINDS, RewindPoint, RewindPreview, RewindRecord, RewindReport};
pub use self::schema::SCHEMA_VERSION;
pub use self::search::{BrowsePage, BrowseQuery, BrowseRow, MAX_PAGE, MAX_SEARCH_CHARS, OFTEN_FORGOTTEN};
use self::snapshot::SHARED_TABLES;
pub use self::snapshot::{Cell, LibrarySnapshot, TableSnapshot};
pub use self::state::{CardState, MASTERED_DAYS};
pub use self::stats::{NextDay, STUDIED_DAYS, StatsView};
pub use self::study::{Ask, NEW_PER_DAY, StudyPage, StudyPrompt, StudyQuery};
pub use self::times::AnswerTimes;
pub use self::today::{DeckPlan, ORDER, Order, Today};
pub use self::unused_media::UnusedMedia;

/// A review just recorded: its event, to undo it by, and its prompt's new
/// schedule.
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize)]
pub struct Reviewed {
    pub review: EventId,
    pub schedule: PromptSchedule,
}

/// Prepared statements kept per connection.
const STATEMENT_CACHE: usize = 128;

/// What [`Library::apply_remote`] did with a batch.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct ApplyReport {
    /// Events stored and applied for the first time.
    pub applied: usize,
    /// Events already stored, skipped.
    pub duplicates: usize,
}

/// One device's copy of the library.
pub struct Library {
    conn: Connection,
    device: DeviceId,
    wall: Box<dyn WallClock>,
    scheduler: Scheduler,
    renderer: kata_render::Renderer,
    /// Where the app logs fields that fell back or were slow.
    render_log: Option<Box<dyn RenderLog>>,
    /// Told after each write commits, so sync can follow.
    on_write: Option<Box<dyn Fn() + Send>>,
    /// Where the next idle render batch starts: just after the last card the
    /// previous batch took. In memory only, so a new session starts again
    /// from the first card.
    render_from: Option<uuid::Uuid>,
    /// Cards the current pass of idle rendering found won't decode
    /// (damaged, or from a newer Kata).
    render_skipped: HashSet<uuid::Uuid>,
    /// Cards whose render ran out of time, tried again at the next launch;
    /// an edit to one renders it again sooner.
    render_later: HashSet<uuid::Uuid>,
    /// The folder of images beside the library file; none for one in memory.
    media_dir: Option<std::path::PathBuf>,
    /// Cards changed inside `in_write`, rendered once it commits: rendering
    /// writes in its own transaction, which can't open inside that one.
    render_after_write: BTreeSet<uuid::Uuid>,
    /// The latest sorted list of cards, kept so its pages needn't sort again.
    order: RefCell<Option<order::KeptOrder>>,
}

/// Where `commit` writes: its own transaction, a savepoint inside the one
/// `in_write` holds, or straight into that one (`commit_whole`).
enum Write<'c> {
    Own(rusqlite::Transaction<'c>),
    Within(rusqlite::Savepoint<'c>),
    Open(&'c Connection),
}

impl std::ops::Deref for Write<'_> {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        match self {
            Self::Own(tx) => tx,
            Self::Within(savepoint) => savepoint,
            Self::Open(conn) => conn,
        }
    }
}

impl Write<'_> {
    fn commit(self) -> rusqlite::Result<()> {
        match self {
            Self::Own(tx) => tx.commit(),
            Self::Within(savepoint) => savepoint.commit(),
            // `in_write` commits it, or rolls it back if anything fails.
            Self::Open(_) => Ok(()),
        }
    }
}

impl Library {
    /// Opens (or creates) the library at `path`.
    ///
    /// # Errors
    /// `NewerSchema` for a file from a newer Kata; database errors otherwise.
    pub fn open(path: &Path, wall: Box<dyn WallClock>) -> Result<Self> {
        let mut lib = Self::init(Connection::open(path)?, wall)?;
        let dir = path.parent().unwrap_or_else(|| Path::new("")).join(media::MEDIA_DIR);
        media::tidy(&dir);
        lib.media_dir = Some(dir);
        Ok(lib)
    }

    /// The library's own file, if it has one on disk.
    #[must_use]
    pub fn file(&self) -> Option<&Path> {
        self.conn.path().filter(|p| !p.is_empty()).map(Path::new)
    }

    /// A library that lives only in memory, for tests and the web demo.
    ///
    /// # Errors
    /// Database errors.
    pub fn open_in_memory(wall: Box<dyn WallClock>) -> Result<Self> {
        Self::init(Connection::open_in_memory()?, wall)
    }

    fn init(mut conn: Connection, wall: Box<dyn WallClock>) -> Result<Self> {
        // Applying one event uses a few dozen distinct statements; a cache
        // smaller than that re-prepares them on every event.
        conn.set_prepared_statement_cache_capacity(STATEMENT_CACHE);
        // Another handle on this file (a command line tool beside the app)
        // waits for a write to finish rather than failing at once. Set it
        // before preparing the schema, which may wait for another opener.
        conn.busy_timeout(BUSY_TIMEOUT)?;
        schema::prepare(&mut conn)?;
        fold::register(&conn)?;
        order::register(&conn)?;
        // A new writer id every time the library is opened, never stored in
        // the file. A copied, restored or rewound file then can't number its
        // changes the same as the original, so no copy goes unnoticed. The
        // cost is one more entry in the version vector per session that writes.
        let device = DeviceId::random();
        Ok(Self {
            conn,
            device,
            wall,
            scheduler: Scheduler::new(DEFAULT_RETENTION)?,
            renderer: kata_render::Renderer::new(),
            render_log: None,
            on_write: None,
            render_from: None,
            render_skipped: HashSet::new(),
            render_later: HashSet::new(),
            media_dir: None,
            render_after_write: BTreeSet::new(),
            order: RefCell::new(None),
        })
    }

    /// Time every field rendered from now on by `clock`, a steady clock the
    /// app supplies: raw HTML still being judged near
    /// `kata_render::MAX_FIELD_TIME` shows as text, and the card is tried
    /// again at the next launch.
    pub fn time_renders(&mut self, clock: Box<dyn kata_render::RenderClock>) {
        self.renderer = kata_render::Renderer::with_clock(clock);
    }

    /// Call `told` after each write commits (never after a read, or a
    /// write that fails), so the app can sync once writes go quiet.
    pub fn on_write(&mut self, told: Box<dyn Fn() + Send>) {
        self.on_write = Some(told);
    }

    /// Tell `log` of every field rendered and stored from now on that fell
    /// back to text or was slow, by card and field, so its cause can be
    /// found and fixed.
    pub fn log_renders(&mut self, log: Box<dyn RenderLog>) {
        self.render_log = Some(log);
    }

    /// The id this session writes under. Each opening of the library gets a
    /// new one, so it is not stable across restarts.
    #[must_use]
    pub fn device(&self) -> DeviceId {
        self.device
    }

    /// Write from now on under a new writer id, as reopening the library
    /// would: what was written so far stays counted under the old one,
    /// which writes nothing more. For a mark that names how far the old
    /// writer had reached and can't be taken back.
    pub fn new_writer(&mut self) {
        self.device = DeviceId::random();
    }

    /// The library's clock: the time it stamps changes and judges due by.
    #[must_use]
    pub fn now_ms(&self) -> i64 {
        self.wall.now_ms()
    }

    // ---------- commands ----------

    /// # Errors
    /// Database errors.
    pub fn create_collection(&mut self, name: &str) -> Result<CollectionId> {
        let id = CollectionId::new();
        self.commit(vec![Op::SetCollection { id, fields: vec![CollectionField::Name(name.into())] }])?;
        Ok(id)
    }

    /// # Errors
    /// `NotFound` if the collection isn't live.
    pub fn set_collection(&mut self, id: CollectionId, fields: Vec<CollectionField>) -> Result<()> {
        self.require_live(Table::Collections, id.as_uuid(), "collection")?;
        let fields = self.changed(Table::Collections, id.as_uuid(), fields, |f| {
            Ok((f.name(), collection_field_value(f)))
        })?;
        if fields.is_empty() {
            return Ok(());
        }
        self.commit(vec![Op::SetCollection { id, fields }]).map(drop)
    }

    /// # Errors
    /// `NotFound` if the collection isn't live.
    pub fn create_deck(&mut self, name: &str, collection: Option<CollectionId>) -> Result<DeckId> {
        if let Some(c) = collection {
            self.require_live(Table::Collections, c.as_uuid(), "collection")?;
        }
        let id = DeckId::new();
        self.commit(vec![Op::SetDeck {
            id,
            fields: vec![DeckField::Name(name.into()), DeckField::Collection(collection)],
        }])?;
        Ok(id)
    }

    /// Assessment dates are kept sorted, each once.
    ///
    /// # Errors
    /// `NotFound` if the deck, or a collection it is moved to, isn't live;
    /// `InvalidInput` for an assessment date not written `YYYY-MM-DD`.
    pub fn set_deck(&mut self, id: DeckId, fields: Vec<DeckField>) -> Result<()> {
        self.require_live(Table::Decks, id.as_uuid(), "deck")?;
        let fields = fields
            .into_iter()
            .map(|f| match f {
                DeckField::Assessments(dates) => {
                    Ok(DeckField::Assessments(crate::date::sorted_dates(&dates)?))
                }
                f => Ok(f),
            })
            .collect::<Result<Vec<_>>>()?;
        // Unchanged fields go first, so resending a deck's current (deleted)
        // collection is a no-op rather than an error.
        let fields =
            self.changed(Table::Decks, id.as_uuid(), fields, |f| Ok((f.name(), deck_field_value(f)?)))?;
        if fields.is_empty() {
            return Ok(());
        }
        for field in &fields {
            if let DeckField::Collection(Some(c)) = field {
                self.require_live(Table::Collections, c.as_uuid(), "collection")?;
            }
            if let DeckField::Parent(Some(d)) = field {
                self.require_live(Table::Decks, d.as_uuid(), "deck")?;
            }
        }
        self.commit(vec![Op::SetDeck { id, fields }]).map(drop)
    }

    /// # Errors
    /// `NotFound` if the deck isn't live.
    pub fn add_card(&mut self, deck: DeckId, card: NewCard) -> Result<CardId> {
        let ids = self.add_cards(deck, vec![card])?;
        Ok(ids[0])
    }

    /// Adds many cards in one transaction, one event per card. The import path.
    ///
    /// # Errors
    /// `NotFound` if the deck isn't live.
    pub fn add_cards(&mut self, deck: DeckId, cards: Vec<NewCard>) -> Result<Vec<CardId>> {
        self.add_cards_with_choices(deck, cards.into_iter().map(|card| (card, Vec::new())).collect())
    }

    /// As `add_cards`, each card with its multiple-choice options (empty
    /// for none), written in the card's one event. The editor's path.
    ///
    /// # Errors
    /// `NotFound` if the deck isn't live; `FieldTooLarge` past 256 KB.
    pub fn add_cards_with_choices(
        &mut self,
        deck: DeckId,
        cards: Vec<(NewCard, Vec<String>)>,
    ) -> Result<Vec<CardId>> {
        self.add_cards_as(deck, cards, None)
    }

    /// # Errors
    /// `NotFound` if the card, or a deck it is moved to, isn't live.
    pub fn edit_card(&mut self, id: CardId, fields: Vec<CardField>) -> Result<()> {
        self.require_live(Table::Cards, id.as_uuid(), "card")?;
        let fields =
            self.changed(Table::Cards, id.as_uuid(), fields, |f| Ok((f.name(), card_field_value(f)?)))?;
        if fields.is_empty() {
            return Ok(());
        }
        for field in &fields {
            if let CardField::Deck(deck) = field {
                self.require_live(Table::Decks, deck.as_uuid(), "deck")?;
            }
        }
        self.commit(vec![Op::SetCard { id, fields }]).map(drop)
    }

    /// Deletes a collection, deck or card. Deleting a deck also deletes its
    /// cards, one event each. A later change on another device brings an
    /// entity back (see `docs/data-model.md`).
    ///
    /// # Errors
    /// `NotFound` if it isn't live.
    pub fn delete(&mut self, target: EntityRef) -> Result<()> {
        // Under the write lock, so the cards chosen are still the deck's when written.
        self.in_write(|lib| {
            let (table, id) = Table::of(target);
            lib.require_live(table, id, "entity")?;
            let mut ops = Vec::new();
            if let EntityRef::Deck(deck) = target {
                let mut stmt =
                    // Every card with activity since its last delete, complete or not:
                    // one known here only from a move into this deck goes too.
                    lib.conn.prepare_cached(
                        "SELECT id FROM cards WHERE deck = ?1 AND touch IS NOT NULL
                         AND (deleted IS NULL OR touch > deleted) ORDER BY id",
                    )?;
                for card in stmt.query_map(params![deck.as_uuid()], |r| r.get::<_, uuid::Uuid>(0))? {
                    ops.push(Op::Delete { target: EntityRef::Card(CardId::from_uuid(card?)), batch: None });
                }
            }
            ops.push(Op::Delete { target, batch: None });
            lib.commit(ops).map(drop)
        })
    }

    /// Whether an entity is live: not deleted, or changed since it was.
    /// A deck is also live while any live card is in it.
    ///
    /// # Errors
    /// Database errors.
    pub fn is_live(&self, target: EntityRef) -> Result<bool> {
        let (table, id) = Table::of(target);
        self.live(table, id)
    }

    /// Records one answer to one prompt, timed by this device's wall clock,
    /// and returns the review's event (to undo it by) and the prompt's new
    /// schedule.
    ///
    /// # Errors
    /// `NotFound` if the card isn't live or doesn't ask this prompt now.
    /// `InvalidInput` if the prompt's last review is dated at the largest
    /// possible time, so no later one can be recorded.
    pub fn review(
        &mut self,
        prompt: PromptRef,
        grade: Grade,
        mode: StudyMode,
        duration_ms: u32,
    ) -> Result<Reviewed> {
        let now = self.wall.now_ms();
        self.review_at(prompt, grade, mode, duration_ms, now)
    }

    /// As [`Library::review`], for an answer given at `at_ms` (it may have
    /// waited to be written): the review keeps that time, or just after the
    /// prompt's last review if that is later.
    ///
    /// An error always means nothing was written: the new schedule is read
    /// back before the write commits, so an answer that fails can be tried
    /// again without being written twice.
    ///
    /// # Errors
    /// As [`Library::review`].
    pub fn review_at(
        &mut self,
        prompt: PromptRef,
        grade: Grade,
        mode: StudyMode,
        duration_ms: u32,
        at_ms: i64,
    ) -> Result<Reviewed> {
        self.require_live(Table::Cards, prompt.card.as_uuid(), "card")?;
        if !self.prompt_active(prompt)? {
            return Err(CoreError::NotFound(format!("prompt {} of card {}", prompt.key, prompt.card)));
        }
        // Strictly after this prompt's last review, even if the wall clock is
        // behind it: the schedule is worked out in review-time order, and a
        // tie would be settled by writer id, not by which answer came later.
        let last = self.schedule(prompt)?.and_then(|s| s.last_review_ms);
        let reviewed_at_ms = match last {
            None => at_ms,
            Some(last) => at_ms.max(last.checked_add(1).ok_or_else(|| {
                CoreError::InvalidInput(
                    "this prompt's last review is dated at the largest possible time".into(),
                )
            })?),
        };
        let (events, schedule) = self.commit_reading(
            vec![Op::Review(Review { prompt, grade, mode, reviewed_at_ms, duration_ms })],
            |conn| {
                queries::schedule_in(conn, prompt)?
                    .ok_or_else(|| CoreError::NotFound(format!("prompt {}", prompt.key)))
            },
        )?;
        let review = events.first().map(|e| e.id).ok_or_else(|| CoreError::NotFound("the review".into()))?;
        Ok(Reviewed { review, schedule })
    }

    /// Undoes the review `review` on every device: it stays stored, and its
    /// prompt's schedule is worked out again without it. Returns the
    /// prompt's schedule. Undoing a review already undone writes nothing.
    /// As with [`Library::review_at`], an error means nothing was written.
    ///
    /// # Errors
    /// `NotFound` if no review with that id is stored.
    pub fn retract(&mut self, review: EventId) -> Result<PromptSchedule> {
        let seq = seq_value(review.seq)?;
        let found: Option<(uuid::Uuid, String, bool)> = self
            .conn
            .prepare_cached(
                "SELECT r.card, r.key, EXISTS (SELECT 1 FROM retracted x WHERE x.device = r.device AND x.seq = r.seq)
                 FROM reviews r WHERE r.device = ?1 AND r.seq = ?2",
            )?
            .query_row(params![review.device.as_uuid(), seq], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?;
        let Some((card, key, retracted)) = found else {
            return Err(CoreError::NotFound(format!("review {} of writer {}", review.seq, review.device)));
        };
        let prompt = PromptRef {
            card: CardId::from_uuid(card),
            key: key.parse().map_err(|_| CoreError::InvalidInput(format!("stored prompt key {key:?}")))?,
        };
        // A prompt the card no longer asks, left with no review, keeps no
        // row: it stands as never reviewed.
        let read = |conn: &Connection| Ok(queries::schedule_in(conn, prompt)?.unwrap_or_default());
        if retracted {
            return read(&self.conn);
        }
        self.commit_reading(vec![Op::Retract { review }], read).map(|(_, schedule)| schedule)
    }

    // ---------- sync ----------

    /// Every stored event, this device's and others', that `seen` doesn't cover,
    /// ordered by device and sequence number.
    ///
    /// # Errors
    /// Database or decoding errors.
    pub fn events_since(&self, seen: &VersionVector) -> Result<Vec<Event>> {
        self.stored_since(seen)?.iter().map(StoredEvent::decode).collect()
    }

    /// As `events_since`, as stored: nothing is decoded, so they take the
    /// memory of their text alone (a line of empty tags decodes to about
    /// 20 times its size). For sending events on.
    ///
    /// # Errors
    /// Database errors.
    pub fn stored_since(&self, seen: &VersionVector) -> Result<Vec<StoredEvent>> {
        let mut events = Vec::new();
        self.each_stored_since(seen, |event| {
            events.push(event);
            Ok::<_, CoreError>(ControlFlow::Continue(()))
        })?;
        Ok(events)
    }

    /// As `stored_since`, handing `visit` the events one at a time, so a
    /// caller that writes them on as it goes holds only what it is writing,
    /// however long the history. Stops early when `visit` breaks.
    ///
    /// # Errors
    /// Database errors, and any error `visit` returns.
    pub fn each_stored_since<E: From<CoreError>>(
        &self,
        seen: &VersionVector,
        mut visit: impl FnMut(StoredEvent) -> std::result::Result<ControlFlow<()>, E>,
    ) -> std::result::Result<(), E> {
        let mut first =
            self.conn.prepare_cached("SELECT MIN(device) FROM events").map_err(CoreError::from)?;
        let mut next = self
            .conn
            .prepare_cached("SELECT MIN(device) FROM events WHERE device > ?1")
            .map_err(CoreError::from)?;
        // One index seek per device, then only the events `seen` lacks.
        let mut device: Option<uuid::Uuid> = first.query_row([], |r| r.get(0)).map_err(CoreError::from)?;
        while let Some(found) = device {
            let writer = DeviceId::from_uuid(found);
            let more =
                self.each_stored_between(writer, seen.get(writer).saturating_add(1), u64::MAX, &mut visit)?;
            if more.is_break() {
                return Ok(());
            }
            device = next.query_row(params![found], |r| r.get(0)).map_err(CoreError::from)?;
        }
        Ok(())
    }

    /// Return the events of `writer` numbered `first` to `last` that are
    /// stored, in order and at most `limit` of them. Gaps are skipped.
    ///
    /// # Errors
    /// Database or decoding errors.
    pub fn events_between(
        &self,
        writer: DeviceId,
        first: u64,
        last: u64,
        limit: usize,
    ) -> Result<Vec<Event>> {
        self.stored_between(writer, first, last, limit)?.iter().map(StoredEvent::decode).collect()
    }

    /// As `events_between`, as stored: nothing is decoded. For sending
    /// events on.
    ///
    /// # Errors
    /// Database errors.
    pub fn stored_between(
        &self,
        writer: DeviceId,
        first: u64,
        last: u64,
        limit: usize,
    ) -> Result<Vec<StoredEvent>> {
        let mut events = Vec::new();
        if limit > 0 {
            // Stopping at the limit is no different from running out.
            let _ = self.each_stored_between(writer, first, last, |event| {
                events.push(event);
                Ok::<_, CoreError>(if events.len() < limit {
                    ControlFlow::Continue(())
                } else {
                    ControlFlow::Break(())
                })
            })?;
        }
        Ok(events)
    }

    /// As `stored_between` with no limit, handing `visit` the events one at
    /// a time and stopping early when it breaks; says whether it did.
    ///
    /// # Errors
    /// Database errors, and any error `visit` returns.
    pub fn each_stored_between<E: From<CoreError>>(
        &self,
        writer: DeviceId,
        first: u64,
        last: u64,
        mut visit: impl FnMut(StoredEvent) -> std::result::Result<ControlFlow<()>, E>,
    ) -> std::result::Result<ControlFlow<()>, E> {
        // Stored numbers fit an i64: a range starting past that holds none,
        // and one ending past it ends at the largest.
        let Ok(first) = i64::try_from(first) else {
            return Ok(ControlFlow::Continue(()));
        };
        let last = i64::try_from(last).unwrap_or(i64::MAX);
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT seq, body FROM events WHERE device = ?1 AND seq BETWEEN ?2 AND ?3 ORDER BY seq",
            )
            .map_err(CoreError::from)?;
        let mut rows = stmt.query(params![writer.as_uuid(), first, last]).map_err(CoreError::from)?;
        while let Some(row) = rows.next().map_err(CoreError::from)? {
            let stored =
                (row.get::<_, i64>(0).map_err(CoreError::from)?, row.get(1).map_err(CoreError::from)?);
            if visit(StoredEvent::new(writer, stored)?)?.is_break() {
                return Ok(ControlFlow::Break(()));
            }
        }
        Ok(ControlFlow::Continue(()))
    }

    /// The last change `device` numbered in this library, or 0 if none: how
    /// far its writes have reached. A writer that has just written counts
    /// one more than before.
    ///
    /// # Errors
    /// Database errors.
    pub fn written_by(&self, device: DeviceId) -> Result<u64> {
        let last: i64 = self
            .conn
            .prepare_cached("SELECT COALESCE(MAX(seq), 0) FROM events WHERE device = ?1")?
            .query_row(params![device.as_uuid()], |r| r.get(0))?;
        Ok(u64::try_from(last).unwrap_or(0))
    }

    /// For each device, the highest seq such that every event from 1 up to it
    /// is stored. A gap stops the run, so the missing event is asked for again.
    ///
    /// # Errors
    /// Database errors.
    pub fn version_vector(&self) -> Result<VersionVector> {
        let mut stmt = self.conn.prepare_cached("SELECT device, seq FROM events ORDER BY device, seq")?;
        let mut seen = VersionVector::default();
        let mut run: Option<(uuid::Uuid, i64)> = None;
        let mut flush = |run: Option<(uuid::Uuid, i64)>| {
            if let Some((device, last)) = run {
                seen.set(DeviceId::from_uuid(device), u64::try_from(last).unwrap_or(0));
            }
        };
        for row in stmt.query_map([], |r| Ok((r.get::<_, uuid::Uuid>(0)?, r.get::<_, i64>(1)?)))? {
            let (device, seq) = row?;
            run = match run {
                Some((d, last)) if d == device => Some((d, if seq == last + 1 { seq } else { last })),
                other => {
                    flush(other);
                    Some((device, i64::from(seq == 1)))
                }
            };
        }
        flush(run);
        Ok(seen)
    }

    /// Applies events from other devices (or this one's, echoed back) in one
    /// transaction. Events already stored are skipped. If any event is
    /// rejected, nothing from the batch is kept.
    ///
    /// # Errors
    /// `InvalidInput` for a malformed event; database errors.
    pub fn apply_remote(&mut self, events: &[Event]) -> Result<ApplyReport> {
        let now = self.wall.now_ms();
        let tx = self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // This device's own events can arrive too, from a copy of its file that
        // went further. Storing them is enough: the next sequence number is
        // read from the log at each command.
        let (mut hlc, _) = position(&tx, self.device)?;
        let mut report = ApplyReport::default();
        let mut applied = Vec::with_capacity(events.len());
        let mut pending = Pending::default();
        for event in events {
            if event.id.seq == 0 || event.hlc.device != event.id.device {
                return Err(CoreError::InvalidInput(format!(
                    "event {}:{} has a sequence of 0 or a clock from another device",
                    event.id.device, event.id.seq
                )));
            }
            let stored = tx
                .prepare_cached("SELECT 1 FROM events WHERE device = ?1 AND seq = ?2")?
                .exists(params![event.id.device.as_uuid(), seq_value(event.id.seq)?])?;
            if stored {
                report.duplicates += 1;
                continue;
            }
            hlc.observe(event.hlc, now);
            apply_event(&tx, event, &mut pending)?;
            insert_event(&tx, event, Made::Elsewhere)?;
            report.applied += 1;
            applied.push(event);
        }
        finish(&tx, &self.scheduler, pending)?;
        // Render each changed card once, however many of its edits arrived.
        let changed = render::cards_to_render(applied);
        render::invalidate(&tx, &changed)?;
        save_hlc(&tx, &hlc)?;
        tx.commit()?;
        self.render_soon(&changed);
        Ok(report)
    }

    /// Clears every projection table and the rendered cache and re-applies
    /// all stored events. Every card then renders in idle batches
    /// (`rerender`), reading correctly meanwhile.
    ///
    /// # Errors
    /// Database or decoding errors.
    pub fn rebuild_projection(&mut self) -> Result<()> {
        let tx = self.conn.transaction()?;
        for (table, _) in SHARED_TABLES.iter().filter(|(t, _)| *t != "events") {
            tx.execute(&format!("DELETE FROM {table}"), [])?;
        }
        tx.execute("DELETE FROM rendered", [])?;
        tx.execute("DELETE FROM strong_spans", [])?;
        {
            let mut pending = Pending::default();
            let mut stmt = tx.prepare("SELECT body FROM events ORDER BY device, seq")?;
            for body in stmt.query_map([], |r| r.get::<_, String>(0))? {
                let event: Event = serde_json::from_str(&body?)?;
                apply_event(&tx, &event, &mut pending)?;
            }
            finish(&tx, &self.scheduler, pending)?;
        }
        tx.commit()?;
        // Every render is gone, so a card held back as timed out renders
        // again, rather than on every read. The events may have repaired a
        // card the pass skipped, so no card stays skipped.
        self.render_later.clear();
        self.render_skipped.clear();
        Ok(())
    }

    /// Count live cards whose rendered HTML is missing, from an older
    /// renderer, or stored as text because time ran out. Those still read
    /// correctly: rendered on the fly, or as stored.
    ///
    /// # Errors
    /// Database errors.
    pub fn stale_renders(&self) -> Result<u32> {
        render::stale_count(&self.conn)
    }

    /// Re-render up to `limit` stale cards and return how many it looked at.
    /// Call it in small batches when the app is idle, at launch and after an
    /// import or sync, until it returns 0: nothing left that it can render.
    /// A card that can't be rendered (damaged, or from a newer Kata) stays
    /// stale; reading it returns its decoding error. Progress is saved batch by batch, so a
    /// quit part-way resumes where it stopped.
    ///
    /// # Errors
    /// Database or decoding errors.
    pub fn rerender(&mut self, limit: u32) -> Result<u32> {
        // A card held back as timed out waits only while that render stands:
        // another program that changed it removed it.
        render::keep_timed_out(&self.conn, &mut self.render_later)?;
        // Start after the previous batch, so a long catch-up doesn't rescan
        // the cards it has done. Past the last card, start a new pass from
        // the first whenever cards went stale behind the batches.
        let mut ids = render::stale_ids(&self.conn, self.render_from, limit)?;
        if ids.is_empty() && self.render_from.take().is_some() {
            // End of a pass, which ran from the first card. Start another
            // only if a card that decoded is stale: one that went stale
            // behind it (an edit, a rebuild, another program). Cards that
            // won't decode would only be skipped again, and cards that ran
            // out of time wait for the next launch.
            let skipped = std::mem::take(&mut self.render_skipped);
            let left: HashSet<_> = skipped.union(&self.render_later).copied().collect();
            if !render::stale_besides(&self.conn, &left)? {
                return Ok(0);
            }
            ids = render::stale_ids(&self.conn, None, limit)?;
        }
        self.render_from = ids.last().copied();
        let looked = u32::try_from(ids.len()).unwrap_or(u32::MAX);
        ids.retain(|id| !self.render_later.contains(id));
        let left = render::fill(&mut self.conn, &self.renderer, self.render_log.as_deref(), &ids)?;
        self.render_skipped.extend(left.undecodable);
        self.render_later.extend(left.timed_out);
        Ok(looked)
    }

    // ---------- internals ----------

    /// Writes and applies one event per op, all in one transaction. Nothing
    /// changes (not even the clock or sequence) if any step fails.
    fn commit(&mut self, ops: Vec<Op>) -> Result<Vec<Event>> {
        self.commit_reading(ops, |_| Ok(())).map(|(events, ())| events)
    }

    /// As `commit`, reading `read` from what the write leaves before it
    /// commits: a read that fails undoes the write, so an error always
    /// means nothing was written.
    fn commit_reading<T>(
        &mut self,
        ops: Vec<Op>,
        read: impl FnOnce(&Connection) -> Result<T>,
    ) -> Result<(Vec<Event>, T)> {
        self.write_ops(ops, read, true)
    }

    /// As `commit`, inside `in_write`, writing straight into its transaction
    /// with no savepoint: a failure anywhere rolls back all `in_write` did.
    /// For one big write (an import batch): under a savepoint SQLite's
    /// in-memory journal grows with the whole batch and is walked again at
    /// the end of every statement, so the time grows with its square.
    fn commit_whole(&mut self, ops: Vec<Op>) -> Result<Vec<Event>> {
        debug_assert!(!self.conn.is_autocommit(), "commit_whole runs inside in_write");
        self.write_ops(ops, |_| Ok(()), false).map(|(events, ())| events)
    }

    fn write_ops<T>(
        &mut self,
        ops: Vec<Op>,
        read: impl FnOnce(&Connection) -> Result<T>,
        savepoint: bool,
    ) -> Result<(Vec<Event>, T)> {
        for op in &ops {
            if op.largest_field() > MAX_FIELD_BYTES {
                return Err(CoreError::FieldTooLarge { limit: MAX_FIELD_BYTES });
            }
        }
        let now = self.wall.now_ms();
        let within = !self.conn.is_autocommit();
        let tx = if within && !savepoint {
            Write::Open(&self.conn)
        } else if within {
            Write::Within(self.conn.savepoint()?)
        } else {
            Write::Own(self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?)
        };
        let (mut hlc, mut seq) = position(&tx, self.device)?;
        let mut events = Vec::with_capacity(ops.len());
        let mut pending = Pending::default();
        // One write is one change: its deletes are one delete, unless they
        // say which they are part of.
        let first = EventId { device: self.device, seq };
        for mut op in ops {
            if let Op::Delete { batch: batch @ None, .. } = &mut op {
                *batch = Some(first);
            }
            let latest = match (&op, target(&op)) {
                (_, Some((table, id))) => entity_clock(&tx, table, id)?,
                (Op::Setting { name, .. }, None) => apply::setting_clock(&tx, name)?,
                (_, None) => None,
            };
            let reading = match latest {
                Some(latest) => hlc.tick_after(latest, now),
                None => hlc.tick(now),
            };
            let event = Event { id: EventId { device: self.device, seq }, hlc: reading, op };
            apply_event(&tx, &event, &mut pending)?;
            insert_event(&tx, &event, Made::Here)?;
            seq += 1;
            events.push(event);
        }
        finish(&tx, &self.scheduler, pending)?;
        let changed = render::cards_to_render(&events);
        render::invalidate(&tx, &changed)?;
        save_hlc(&tx, &hlc)?;
        let read = read(&tx)?;
        tx.commit()?;
        if within {
            self.render_after_write.extend(changed);
        } else {
            self.render_soon(&changed);
            self.told_of_write();
        }
        Ok((events, read))
    }

    /// A write committed: tell whoever asked (sync).
    fn told_of_write(&self) {
        if let Some(told) = &self.on_write {
            told();
        }
    }

    /// Run `f` holding the write lock, so what it reads stays true until
    /// what it writes is committed: another program on the file waits.
    /// A `commit` inside joins this transaction; nothing is kept if `f` fails.
    fn in_write<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        // Inside another write, join it: its commit or rollback decides.
        if !self.conn.is_autocommit() {
            self.conn.execute_batch("SAVEPOINT in_write")?;
            let done = f(self);
            let end =
                if done.is_ok() { "RELEASE in_write" } else { "ROLLBACK TO in_write; RELEASE in_write" };
            self.conn.execute_batch(end)?;
            return done;
        }
        self.conn.execute_batch("BEGIN IMMEDIATE")?;
        let done = f(self).and_then(|value| {
            self.conn.execute_batch("COMMIT")?;
            Ok(value)
        });
        if done.is_err() && !self.conn.is_autocommit() {
            let _ = self.conn.execute_batch("ROLLBACK");
        }
        let changed = std::mem::take(&mut self.render_after_write);
        if done.is_ok() {
            self.render_soon(&changed);
            self.told_of_write();
        }
        done
    }

    /// Render a small change's cards now, after its transaction has
    /// committed; leave a bigger one (an import, a sync batch) to `rerender`
    /// in idle batches, so it returns at once. Either way the change stands:
    /// its transaction already removed the old HTML, so a card not yet
    /// rendered reads correctly (on the fly) and counts in `stale_renders`,
    /// across quits too. A render failure is therefore not the command's.
    /// A changed card the current pass skipped is skipped no longer, so the
    /// pass looks at it again, unless rendering it now shows it still won't
    /// decode.
    fn render_soon(&mut self, cards: &BTreeSet<uuid::Uuid>) {
        for id in cards {
            self.render_skipped.remove(id);
            self.render_later.remove(id);
        }
        if cards.len() <= RENDER_AT_ONCE {
            let ids: Vec<_> = cards.iter().copied().collect();
            let left = render::fill(&mut self.conn, &self.renderer, self.render_log.as_deref(), &ids)
                .unwrap_or_default();
            self.render_skipped.extend(left.undecodable);
            self.render_later.extend(left.timed_out);
        }
    }

    /// Keeps only the fields whose value differs from what is stored. An edit
    /// that changes nothing writes no event, so it can't bring back an entity
    /// deleted on another device.
    fn changed<F>(
        &self,
        table: Table,
        id: uuid::Uuid,
        fields: Vec<F>,
        column: impl Fn(&F) -> Result<(&'static str, Value)>,
    ) -> Result<Vec<F>> {
        let mut kept = Vec::with_capacity(fields.len());
        let mut named = std::collections::HashSet::with_capacity(fields.len());
        for field in fields {
            let (name, value) = column(&field)?;
            // Applied in order at one clock, a second value for a field would
            // lose to the first; refuse the edit rather than drop it quietly.
            if !named.insert(name) {
                return Err(CoreError::InvalidInput(format!("the field {name} is named twice in one edit")));
            }
            // `name` is one of the fixed names from the field enums, never user input.
            let sql = format!("SELECT {name} FROM {} WHERE id = ?1", table.name());
            let stored: Value = self.conn.prepare_cached(&sql)?.query_row(params![id], |r| r.get(0))?;
            if stored != value {
                kept.push(field);
            }
        }
        Ok(kept)
    }

    fn live(&self, table: Table, id: uuid::Uuid) -> Result<bool> {
        let sql = match table {
            Table::Decks => format!("SELECT {DECK_IS_LIVE} FROM decks d WHERE d.id = ?1"),
            Table::Collections | Table::Cards => {
                format!("SELECT live FROM {} WHERE id = ?1", table.name())
            }
        };
        let live: Option<bool> =
            self.conn.prepare_cached(&sql)?.query_row(params![id], |r| r.get(0)).optional()?;
        Ok(live == Some(true))
    }

    fn require_live(&self, table: Table, id: uuid::Uuid, what: &str) -> Result<()> {
        if self.live(table, id)? { Ok(()) } else { Err(CoreError::NotFound(format!("{what} {id}"))) }
    }
}

/// The most cards a change renders before returning. Bigger changes render
/// in idle batches instead.
const RENDER_AT_ONCE: usize = 32;

/// How long a write waits for another handle's write to finish.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// This device's clock and next sequence number, as stored. Read inside each
/// write transaction, so another handle on the same file is never overtaken.
fn position(conn: &Connection, device: DeviceId) -> Result<(HlcClock, u64)> {
    let stored: Option<String> = conn
        .prepare_cached("SELECT value FROM meta WHERE key = 'hlc'")?
        .query_row([], |r| r.get(0))
        .optional()?;
    let last: Option<Hlc> = stored.map(|json| serde_json::from_str(&json)).transpose()?;
    let last_seq: i64 = conn
        .prepare_cached("SELECT COALESCE(MAX(seq), 0) FROM events WHERE device = ?1")?
        .query_row(params![device.as_uuid()], |r| r.get(0))?;
    Ok((HlcClock::new(device, last), u64::try_from(last_seq).unwrap_or(0) + 1))
}

fn save_hlc(conn: &Connection, hlc: &HlcClock) -> Result<()> {
    if let Some(last) = hlc.last() {
        conn.execute(
            "INSERT INTO meta (key, value) VALUES ('hlc', ?1)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            params![serde_json::to_string(&last)?],
        )?;
    }
    Ok(())
}

/// An event as stored: its id, and its JSON undecoded.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct StoredEvent {
    id: EventId,
    /// The event's JSON, one line, as `serde_json` writes it. Private, so
    /// only the library makes one, and the text is always its stored line.
    body: String,
}

impl StoredEvent {
    fn new(device: DeviceId, (seq, body): (i64, String)) -> Result<Self> {
        let seq = u64::try_from(seq)
            .map_err(|_| CoreError::InvalidInput(format!("stored sequence number {seq}")))?;
        Ok(Self { id: EventId { device, seq }, body })
    }

    #[must_use]
    pub const fn id(&self) -> EventId {
        self.id
    }

    /// The event's JSON, one line with no newline, as stored.
    #[must_use]
    pub fn body(&self) -> &str {
        &self.body
    }

    /// The event itself.
    ///
    /// # Errors
    /// `Json` if the stored text isn't an event.
    pub fn decode(&self) -> Result<Event> {
        Ok(serde_json::from_str(&self.body)?)
    }
}

/// Store `event`. With a `limit`, refuse one whose body is over `limit`
/// bytes, or that any reader would refuse (`untrusted::check_line`), so
/// nothing is written that can't sync.
/// Where an event being stored was made, which decides how a stored body
/// past the line limits is refused.
#[derive(Clone, Copy)]
enum Made {
    /// On this device: the change is too large, and the user is told so.
    Here,
    /// On another device: the event is unusable, so the file it came in is
    /// skipped like any other damaged one.
    Elsewhere,
}

/// Store an event's body as this device writes it. A body must fit the
/// line limits whoever made it: every export, backup and sync file holds it
/// as one line, and a longer one would be refused there. Another device's
/// event can grow when stored (a uuid gains its hyphens), so it's checked
/// as stored, not as it arrived.
fn insert_event(conn: &Connection, event: &Event, made: Made) -> Result<()> {
    let body = serde_json::to_string(event)?;
    let too_long = body.len() > MAX_CHANGE_BYTES;
    if too_long || crate::untrusted::check_line(&body).is_err() {
        return Err(match made {
            Made::Here if too_long => CoreError::ChangeTooLarge { limit: MAX_CHANGE_BYTES },
            Made::Here => CoreError::TooManyValues { limit: crate::untrusted::MAX_VALUES },
            Made::Elsewhere => CoreError::InvalidInput(format!(
                "event {}:{} is past the line limits once stored",
                event.id.device, event.id.seq
            )),
        });
    }
    conn.prepare_cached("INSERT INTO events (device, seq, hlc, body) VALUES (?1, ?2, ?3, ?4)")?
        .execute(params![event.id.device.as_uuid(), seq_value(event.id.seq)?, hlc_key(&event.hlc), body])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::ManualClock;

    /// A write that holds the lock can call another that takes it: the inner
    /// one joins, and its changes stand or fall with the outer one.
    #[test]
    fn a_write_under_the_lock_can_call_another() {
        let mut lib = Library::open_in_memory(Box::new(ManualClock::new(1_764_800_000_000))).unwrap();
        let kept = lib.create_deck("Kept", None).unwrap();
        let undone = lib.create_deck("Undone", None).unwrap();
        lib.in_write(|lib| lib.delete(EntityRef::Deck(kept))).unwrap();
        assert!(!lib.is_live(EntityRef::Deck(kept)).unwrap());
        let failed: Result<()> = lib.in_write(|lib| {
            lib.delete_tree(undone)?;
            Err(CoreError::InvalidInput("stop".into()))
        });
        assert!(failed.is_err());
        assert!(lib.is_live(EntityRef::Deck(undone)).unwrap(), "the outer write failed, so nothing stands");
    }
}
