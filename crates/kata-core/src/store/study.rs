// SPDX-License-Identifier: AGPL-3.0-or-later
//! What each study mode asks, a page at a time, with each prompt's plain
//! answer and its multiple-choice options.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::num::NonZeroU16;
use std::rc::Rc;

use kata_render::Picture;
use rusqlite::types::Value;
use rusqlite::{OptionalExtension as _, Transaction, params, params_from_iter};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::Library;
use super::apply::NOT_RETRACTED;
use super::codec::{kind_from_text, list_from_json};
use super::queries::{ASKABLE, PromptView, STORED_CARD, Scope, StoredCard, parse_key};
use super::search::{MAX_PAGE, from_hex, to_hex};
use super::settings::workload_of;
use super::state::{CardState, STATE_OF_K};
use super::today;
use crate::answer::{Answer, answer_key, answer_of, cloze_answer, named, short_answer};
use crate::day::Day;
use crate::error::{CoreError, Result};
use crate::ids::PromptRef;
use crate::ids::{CardId, DeckId, PromptKey};
use crate::model::{CardKind, StudyMode};

/// New cards Review due adds a day unless set otherwise, across the library
/// (decision 47): a card counts from its first review, on whichever device.
pub const NEW_PER_DAY: u32 = 20;

/// Wrong options a multiple-choice prompt shows beside the right answer.
const WRONG_OPTIONS: usize = 3;

/// The most answers of other cards looked at for one prompt's options: a
/// deck that has too few different short answers among them can't give
/// that prompt a fair choice.
const OPTION_LOOKS: usize = 200;

/// The most clozes of one other card looked at for options.
const CLOZES_LOOKED_AT: usize = 8;

/// What to study: where, how, on which of the user's days, and at most
/// how many cards (one for each prompt, as the pile shows them; `None` for
/// all the mode asks).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct StudyQuery {
    pub scope: Scope,
    pub mode: StudyMode,
    pub day: Day,
    pub cards: Option<u32>,
    /// What Flip asks; the other modes ask as they always do.
    pub ask: Ask,
}

/// What a Flip session asks.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Ask {
    /// Today's offer with a daily time or on a holiday; otherwise
    /// everything due and the day's new cards (Phase 6's rule).
    #[default]
    Today,
    /// Phase 6's rule whatever the daily time: a deck's "due in all", and
    /// "Keep going" once today's offer is done (decision 94).
    AllDue,
    /// Before a holiday, what falls due while away, soonest first
    /// (decision 87).
    Early,
}

/// One prompt to ask.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyPrompt {
    pub view: PromptView,
    pub state: CardState,
    /// The answer as plain text, when it is short enough to type or pick.
    pub answer: Option<String>,
    /// Multiple choice only: the right answer and three wrong ones, in an
    /// order fixed by the prompt.
    pub options: Vec<String>,
}

/// A page of a session, and where the next one starts.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyPage {
    pub prompts: Vec<StudyPrompt>,
    /// Pass back to get the page after this one; `None` on the last.
    pub next: Option<String>,
    /// How many prompts this page and the ones after it ask, as things
    /// stand when it is read. Every page of Flip and Cram, and of a mode
    /// with a card limit, is counted; other modes count the first page only.
    pub total: Option<u32>,
}

/// The parts of a session, in the order they are asked. Each is fixed by
/// the time the session began, so answering a card never brings it round
/// again: its due time and last review move past that time.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Part {
    /// Due when the session began, most overdue first.
    Due,
    /// Reviewed before the session began, not due: the ones reviewed
    /// longest ago first.
    Seen,
    /// Never reviewed, by card, then the card's order.
    New,
}

impl Part {
    fn of(mode: StudyMode) -> &'static [Self] {
        match mode {
            StudyMode::Flip => &[Self::Due, Self::New],
            StudyMode::Typed | StudyMode::MultipleChoice | StudyMode::Match | StudyMode::Cram => {
                &[Self::Due, Self::Seen, Self::New]
            }
        }
    }

    /// SQL over the prompt `p`, adding the session's start to `args` when
    /// the part depends on it.
    fn condition(self, start_ms: i64, args: &mut Vec<Value>) -> String {
        if self == Self::New {
            return "p.due IS NULL".into();
        }
        args.push(Value::Integer(start_ms));
        let start = args.len();
        match self {
            Self::Due => format!("p.due <= ?{start}"),
            _ => format!("p.due > ?{start} AND p.last_review <= ?{start}"),
        }
    }

    /// SQL for the value the part is ordered by, before card and order.
    const fn sort(self) -> &'static str {
        match self {
            Self::Due => "p.due",
            Self::Seen => "p.last_review",
            Self::New => "0",
        }
    }

    /// SQL for the part's order, as a row value.
    const fn order(self) -> &'static str {
        match self {
            Self::Due => "p.due, p.card, p.ord",
            Self::Seen => "p.last_review, p.card, p.ord",
            Self::New => "p.card, p.ord",
        }
    }

    const fn byte(self) -> u8 {
        match self {
            Self::Due => 0,
            Self::Seen => 1,
            Self::New => 2,
        }
    }

    const fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Due),
            1 => Some(Self::Seen),
            2 => Some(Self::New),
            _ => None,
        }
    }
}

/// A prompt's place in a session's order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Place {
    part: Part,
    sort: i64,
    card: Uuid,
    ord: i64,
}

/// Where a page ends: when the session began, how many prompts it gave
/// before, and the last one's place.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Cursor {
    start_ms: i64,
    given: u32,
    at: Place,
}

/// The cursor's length in bytes: start, given, part, sort, card, order.
const CURSOR_BYTES: usize = 8 + 4 + 1 + 8 + 16 + 8;

impl Cursor {
    /// Lower-case hex of the fields in order: opaque to callers, and
    /// decoded strictly.
    fn encode(&self) -> String {
        let mut bytes = Vec::with_capacity(CURSOR_BYTES);
        bytes.extend(self.start_ms.to_be_bytes());
        bytes.extend(self.given.to_be_bytes());
        bytes.push(self.at.part.byte());
        bytes.extend(self.at.sort.to_be_bytes());
        bytes.extend(self.at.card.as_bytes());
        bytes.extend(self.at.ord.to_be_bytes());
        to_hex(bytes)
    }

    fn decode(text: &str) -> Result<Self> {
        let bytes = from_hex(text).ok_or(CoreError::BadCursor)?;
        let bytes: [u8; CURSOR_BYTES] = bytes.try_into().map_err(|_| CoreError::BadCursor)?;
        let (start, rest) = bytes.split_first_chunk::<8>().ok_or(CoreError::BadCursor)?;
        let (given, rest) = rest.split_first_chunk::<4>().ok_or(CoreError::BadCursor)?;
        let (part, rest) = rest.split_first().ok_or(CoreError::BadCursor)?;
        let (sort, rest) = rest.split_first_chunk::<8>().ok_or(CoreError::BadCursor)?;
        let (card, rest) = rest.split_first_chunk::<16>().ok_or(CoreError::BadCursor)?;
        let ord = rest.first_chunk::<8>().ok_or(CoreError::BadCursor)?;
        Ok(Self {
            start_ms: i64::from_be_bytes(*start),
            given: u32::from_be_bytes(*given),
            at: Place {
                part: Part::from_byte(*part).ok_or(CoreError::BadCursor)?,
                sort: i64::from_be_bytes(*sort),
                card: Uuid::from_bytes(*card),
                ord: i64::from_be_bytes(*ord),
            },
        })
    }
}

/// Where today's session stands: when it began and how many prompts it has
/// given. No place in the day's order: a near deck's rank is part of that
/// place, and ranks move when an assessment or a nice mark changes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct TodayCursor {
    start_ms: i64,
    given: u32,
}

/// Tag, start, given.
const TODAY_CURSOR_BYTES: usize = 1 + 8 + 4;

/// A today cursor's first byte, in hex. A [`Cursor`] starts with its
/// session's start time, whose first byte is 0 for any time Kata sees, so
/// the two never read as each other.
const TODAY_TAG: &str = "54";

impl TodayCursor {
    fn encode(&self) -> String {
        let mut bytes = Vec::with_capacity(TODAY_CURSOR_BYTES);
        bytes.extend(from_hex(TODAY_TAG).unwrap_or_default());
        bytes.extend(self.start_ms.to_be_bytes());
        bytes.extend(self.given.to_be_bytes());
        to_hex(bytes)
    }

    fn decode(text: &str) -> Result<Self> {
        let bytes = from_hex(text).ok_or(CoreError::BadCursor)?;
        let bytes: [u8; TODAY_CURSOR_BYTES] = bytes.try_into().map_err(|_| CoreError::BadCursor)?;
        if !text.starts_with(TODAY_TAG) {
            return Err(CoreError::BadCursor);
        }
        let (start, rest) = bytes[1..].split_first_chunk::<8>().ok_or(CoreError::BadCursor)?;
        let given = rest.first_chunk::<4>().ok_or(CoreError::BadCursor)?;
        Ok(Self { start_ms: i64::from_be_bytes(*start), given: u32::from_be_bytes(*given) })
    }
}

/// A prompt as the session's order reads it.
struct Row {
    at: Place,
    key: PromptKey,
    kind: CardKind,
    stored: StoredCard,
}

/// What a prompt asks in the session's mode, when the mode can ask it.
struct Asked {
    answer: Option<Answer>,
    options: Vec<String>,
}

/// One read of a session's order.
struct Session<'a> {
    snapshot: &'a Transaction<'a>,
    query: &'a StudyQuery,
    start_ms: i64,
    /// New cards Flip begins a day.
    new_per_day: u32,
    /// How many prompts this read has looked for options for.
    searches: Cell<usize>,
    /// Each deck's answers for one side, once many prompts need them.
    pools: RefCell<HashMap<(Uuid, Side), Rc<Pool>>>,
}

/// Which side of other cards gives options for a prompt.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Side {
    Front,
    Back,
    Cloze,
}

impl Side {
    const fn of(key: PromptKey) -> Self {
        match key {
            PromptKey::Front => Self::Front,
            PromptKey::Back => Self::Back,
            PromptKey::Cloze(_) => Self::Cloze,
        }
    }

    /// A key that asks this side, for [`answers_like`].
    const fn key(self) -> PromptKey {
        match self {
            Self::Front => PromptKey::Front,
            Self::Back => PromptKey::Back,
            Self::Cloze => PromptKey::Cloze(NonZeroU16::MIN),
        }
    }
}

/// A deck's live cards by id, each with the answers it gives for one side.
type Pool = Vec<(Uuid, Vec<Answer>)>;

/// Option searches one read makes before it reads each deck's answers
/// once: a page of practice looks for a few, and reading a big deck would
/// cost it more than it saves; counting a whole session looks for many.
const POOL_AFTER: usize = 64;

impl Library {
    /// A page of the prompts a study session asks, in the mode's order,
    /// starting after `after` (a page's `next`), `limit` prompts at most.
    /// Flip asks what is due, most overdue first, then new cards up to
    /// the day's new cards ([`NEW_PER_DAY`] unless set). The other modes ask what is due, then what was
    /// reviewed longest ago, then new cards; typed answer, multiple choice and
    /// match only prompts with a short answer (and multiple choice only those
    /// with three wrong options). Suspended and deleted cards are never
    /// asked. A later page of today's offer needs [`Library::study_holding`].
    ///
    /// # Errors
    /// `BadCursor` for an `after` no page gave; `InvalidInput` for a limit
    /// of 0 or over [`MAX_PAGE`], a session of 0 cards, or a later page of
    /// today's offer.
    pub fn study(&self, query: &StudyQuery, after: Option<&str>, limit: u32) -> Result<StudyPage> {
        self.study_holding(query, after, limit, &[])
    }

    /// As [`Library::study`], for a session that holds `holding`: every
    /// prompt it has been given, whether waiting, skipped, set aside or
    /// answered (an answer may not have reached the library yet). Every page
    /// leaves them out, and its count with them, so a prompt put back by Undo
    /// while a page is read is asked once, from where it waits.
    ///
    /// # Errors
    /// As [`Library::study`]; `InvalidInput` for a later page of today's
    /// offer holding fewer prompts than the session was given, as it would
    /// give some of them again.
    pub fn study_holding(
        &self,
        query: &StudyQuery,
        after: Option<&str>,
        limit: u32,
        holding: &[PromptRef],
    ) -> Result<StudyPage> {
        if limit == 0 || limit > MAX_PAGE {
            return Err(CoreError::InvalidInput(format!("a page holds 1 to {MAX_PAGE} prompts")));
        }
        if query.cards == Some(0) {
            return Err(CoreError::InvalidInput("a session asks 1 card or more".into()));
        }
        if query.mode == StudyMode::Flip && query.ask == Ask::Early {
            return self.study_today(query, after, limit, holding);
        }
        if query.mode == StudyMode::Flip && query.ask == Ask::Today {
            // With a daily time, or on a holiday, Flip asks today's offer. A
            // later page keeps the kind its session began with, so a daily
            // time changed meanwhile, or a holiday begun at midnight, never
            // strands a session.
            let todays = if let Some(text) = after {
                text.starts_with(TODAY_TAG)
            } else {
                let workload = workload_of(&self.conn)?;
                workload.daily_minutes.is_some() || today::holiday_end(&workload, query.day.date()).is_some()
            };
            if todays {
                return self.study_today(query, after, limit, holding);
            }
        }
        let cursor = after.map(Cursor::decode).transpose()?;
        let snapshot = self.read_snapshot()?;
        let session = Session {
            snapshot: &snapshot,
            query,
            start_ms: cursor.map_or_else(|| self.wall.now_ms(), |c| c.start_ms),
            new_per_day: workload_of(&snapshot)?.new_per_day,
            searches: Cell::new(0),
            pools: RefCell::new(HashMap::new()),
        };
        let given = cursor.map_or(0, |c| c.given);
        let cap = query.cards.unwrap_or(u32::MAX);
        let room = cap.saturating_sub(given);
        let need = limit.min(room);
        // A mode that filters counts by walking on past the page: on the first
        // page, and on later ones when a card limit bounds the walk. The
        // others count in SQL, from the page's place on.
        let counting = !session.counts_in_sql() && (cursor.is_none() || query.cards.is_some());
        let held: HashSet<PromptRef> = holding.iter().copied().collect();
        let mut found: Vec<(Row, Asked)> = Vec::new();
        let mut more = false;
        let mut eligible: u32 = 0;
        if need > 0 {
            session.walk(cursor.map(|c| c.at), |row| {
                if held.contains(&PromptRef { card: CardId::from_uuid(row.at.card), key: row.key }) {
                    return Ok(true);
                }
                let Some(asked) = session.ask(&row)? else { return Ok(true) };
                eligible += 1;
                if found.len() < need as usize {
                    found.push((row, asked));
                } else {
                    more = true;
                }
                let page_done = found.len() == need as usize && (more || need == room);
                Ok(!(page_done && (!counting || eligible >= room)))
            })?;
        }
        // What this page and the ones after it ask, as things stand now: a
        // later page counts again, so cards deleted meanwhile drop out.
        let total = if counting {
            Some(eligible.min(room))
        } else if session.counts_in_sql() {
            let from = cursor.map(|c| c.at);
            Some(session.count(from)?.saturating_sub(session.count_held(from, &held)?).min(room))
        } else {
            None
        };
        let next = match found.last() {
            Some((row, _)) if more && need < room => Some(
                Cursor {
                    start_ms: session.start_ms,
                    given: given + u32::try_from(found.len()).unwrap_or(u32::MAX),
                    at: row.at,
                }
                .encode(),
            ),
            _ => None,
        };
        let now = self.wall.now_ms();
        let mut prompts = Vec::with_capacity(found.len());
        for (row, asked) in found {
            let card = row.at.card;
            let state = card_state(&snapshot, now, card)?;
            prompts.push(StudyPrompt {
                view: self.prompt_view(&snapshot, card, row.key, row.stored)?,
                state,
                answer: asked.answer.map(|a| a.text),
                options: asked.options,
            });
        }
        Ok(StudyPage { prompts, next, total })
    }

    /// Flip with a daily time: today's offer in `query`'s scope, in the day's
    /// order; or, asked early, the early list, soonest first. Each page reads
    /// the offer again as of the session's start, so answers given since
    /// leave it, and leaves out what the session holds; so nothing is asked
    /// twice or passed over, however the order moves meanwhile.
    fn study_today(
        &self,
        query: &StudyQuery,
        after: Option<&str>,
        limit: u32,
        holding: &[PromptRef],
    ) -> Result<StudyPage> {
        let holding: HashSet<PromptRef> = holding.iter().copied().collect();
        let cursor = after.map(TodayCursor::decode).transpose()?;
        let snapshot = self.read_snapshot()?;
        let start_ms = cursor.map_or_else(|| self.wall.now_ms(), |c| c.start_ms);
        let offer =
            today::offer(&snapshot, &self.scheduler, &query.day, today::ORDER, start_ms, today::Read::Offer)?;
        let given = cursor.map_or(0, |c| c.given);
        if holding.len() < given as usize {
            return Err(CoreError::InvalidInput(
                "a later page of today's offer needs every prompt the session was given".into(),
            ));
        }
        let room = query.cards.unwrap_or(u32::MAX).saturating_sub(given);
        let asked = if query.ask == Ask::Early { &offer.early } else { &offer.places };
        let within = match query.scope {
            Scope::All => None,
            Scope::Deck(deck) => Some(super::tree::subtree(&snapshot, deck.as_uuid())?),
        };
        let rest: Vec<&today::Candidate> = asked
            .iter()
            .filter(|c| within.as_ref().is_none_or(|decks| decks.contains(&c.deck)))
            .filter(|c| !holding.contains(&c.prompt))
            .collect();
        let total = u32::try_from(rest.len()).unwrap_or(u32::MAX).min(room);
        let taken = limit.min(total);
        let take = taken as usize;
        let next = (take > 0 && take < rest.len() && taken < room)
            .then(|| TodayCursor { start_ms, given: given + taken }.encode());
        let now = self.wall.now_ms();
        let mut prompts = Vec::with_capacity(take);
        for c in &rest[..take] {
            let card = c.at.card;
            let stored = snapshot
                .prepare_cached(&format!(
                    "SELECT {STORED_CARD} FROM cards k WHERE k.id = ?1 AND k.kind IS NOT NULL"
                ))?
                .query_row(params![card], |r| StoredCard::from_row(r, 0))?;
            let answer = answer_of(kind_from_text(&stored.kind)?, c.prompt.key, &stored.front, &stored.back);
            prompts.push(StudyPrompt {
                view: self.prompt_view(&snapshot, card, c.prompt.key, stored)?,
                state: card_state(&snapshot, now, card)?,
                answer: answer.map(|a| a.text),
                options: Vec::new(),
            });
        }
        Ok(StudyPage { prompts, next, total: Some(total) })
    }

    /// What `mode` asks of card `id` now: each of its active prompts, in
    /// card order, that the mode can ask, as a session shows it (the same
    /// answer and options). Empty for a card suspended or gone. The review
    /// screen reads a card on screen again with this after it is edited.
    ///
    /// # Errors
    /// Database or decoding errors.
    pub fn study_card(&self, id: CardId, mode: StudyMode) -> Result<Vec<StudyPrompt>> {
        let snapshot = self.read_snapshot()?;
        let rows: Vec<(i64, String, StoredCard)> = snapshot
            .prepare_cached(&format!(
                "SELECT p.ord, p.key, {STORED_CARD} FROM prompts p JOIN cards k ON k.id = p.card
                 WHERE p.card = ?1 AND k.live = 1 AND k.kind IS NOT NULL AND {ASKABLE} ORDER BY p.ord"
            ))?
            .query_map(params![id.as_uuid()], |r| Ok((r.get(0)?, r.get(1)?, StoredCard::from_row(r, 2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let Some(deck) = rows.first().map(|(_, _, stored)| stored.deck) else {
            return Ok(Vec::new());
        };
        let now = self.wall.now_ms();
        let query = StudyQuery {
            scope: Scope::Deck(DeckId::from_uuid(deck)),
            mode,
            day: Day::utc(now),
            cards: None,
            ask: Ask::Today,
        };
        let session = Session {
            snapshot: &snapshot,
            query: &query,
            start_ms: now,
            new_per_day: workload_of(&snapshot)?.new_per_day,
            searches: Cell::new(0),
            pools: RefCell::new(HashMap::new()),
        };
        let state = card_state(&snapshot, now, id.as_uuid())?;
        let mut prompts = Vec::with_capacity(rows.len());
        for (ord, key, stored) in rows {
            let row = Row {
                at: Place { part: Part::Due, sort: 0, card: id.as_uuid(), ord },
                key: parse_key(&key)?,
                kind: kind_from_text(&stored.kind)?,
                stored,
            };
            let Some(asked) = session.ask(&row)? else { continue };
            prompts.push(StudyPrompt {
                view: self.prompt_view(&snapshot, row.at.card, row.key, row.stored)?,
                state,
                answer: asked.answer.map(|a| a.text),
                options: asked.options,
            });
        }
        Ok(prompts)
    }

    /// The earliest time after now that a prompt in `scope` falls due: when
    /// there will next be something to review.
    ///
    /// # Errors
    /// Database errors.
    pub fn next_due(&self, scope: Scope) -> Result<Option<i64>> {
        let mut args = vec![Value::Integer(self.wall.now_ms())];
        let scope = scope_sql("p", scope, &mut args);
        let sql = format!(
            "SELECT p.due FROM prompts p WHERE {ASKABLE}{scope} AND p.due > ?1 ORDER BY p.due LIMIT 1"
        );
        Ok(self.conn.prepare_cached(&sql)?.query_row(params_from_iter(args), |r| r.get(0)).optional()?)
    }
}

/// The SQL that keeps prompts of `part` placed after `at`, adding its
/// values to `args`.
fn past(part: Part, at: Place, args: &mut Vec<Value>) -> String {
    let mut place = Vec::with_capacity(3);
    if part != Part::New {
        args.push(Value::Integer(at.sort));
        place.push(format!("?{}", args.len()));
    }
    args.push(Value::Blob(at.card.as_bytes().to_vec()));
    place.push(format!("?{}", args.len()));
    args.push(Value::Integer(at.ord));
    place.push(format!("?{}", args.len()));
    format!(" AND ({}) > ({})", part.order(), place.join(", "))
}

impl Session<'_> {
    /// Whether every prompt of the mode's parts is asked, so the session
    /// can be counted without reading each one.
    const fn counts_in_sql(&self) -> bool {
        matches!(self.query.mode, StudyMode::Flip | StudyMode::Cram)
    }

    /// The SQL conditions for `part` over the prompt `p`, adding their
    /// values to `args`.
    fn conditions(&self, part: Part, args: &mut Vec<Value>) -> String {
        let scope = scope_sql("p", self.query.scope, args);
        let mut sql = format!("{ASKABLE}{scope} AND {}", part.condition(self.start_ms, args));
        if part == Part::New && self.query.mode == StudyMode::Flip {
            args.push(Value::Integer(self.query.day.start_ms()));
            args.push(Value::Integer(self.query.day.end_ms()));
            let begun = begun_today(args.len() - 1, args.len());
            let scope = scope_sql("q", self.query.scope, args);
            args.push(Value::Integer(i64::from(self.new_per_day)));
            // A card begun today already took its slot, so its other new
            // prompts come too; then the first other cards with a new prompt,
            // up to the day's slots left. The cards begun are read once.
            let _ = write!(
                sql,
                " AND p.card IN (WITH b AS MATERIALIZED ({begun}) SELECT card FROM b
                   UNION SELECT card FROM (SELECT DISTINCT q.card AS card FROM prompts q
                     WHERE q.active = 1 AND q.studyable = 1{scope} AND q.due IS NULL AND q.card NOT IN b
                     ORDER BY q.card LIMIT (SELECT MAX(0, ?{} - COUNT(*)) FROM b)))",
                args.len()
            );
        }
        sql
    }

    /// How many prompts the session asks after `from` (all of them for
    /// `None`), for modes that ask every one.
    fn count(&self, from: Option<Place>) -> Result<u32> {
        let mut total = 0;
        for &part in Part::of(self.query.mode) {
            let after = match from {
                Some(at) if at.part > part => continue,
                Some(at) if at.part == part => Some(at),
                _ => None,
            };
            let mut args = Vec::new();
            let mut sql =
                format!("SELECT COUNT(*) FROM prompts p WHERE {}", self.conditions(part, &mut args));
            if let Some(at) = after {
                sql.push_str(&past(part, at, &mut args));
            }
            let n: u32 =
                self.snapshot.prepare_cached(&sql)?.query_row(params_from_iter(args), |r| r.get(0))?;
            total += n;
        }
        Ok(total)
    }

    /// How many of `held` the session would ask after `from`: one keyed
    /// read each, as a session holds few.
    fn count_held(&self, from: Option<Place>, held: &HashSet<PromptRef>) -> Result<u32> {
        if held.is_empty() {
            return Ok(0);
        }
        let mut total = 0;
        for &part in Part::of(self.query.mode) {
            let after = match from {
                Some(at) if at.part > part => continue,
                Some(at) if at.part == part => Some(at),
                _ => None,
            };
            let mut args = Vec::new();
            let mut sql =
                format!("SELECT COUNT(*) FROM prompts p WHERE {}", self.conditions(part, &mut args));
            if let Some(at) = after {
                sql.push_str(&past(part, at, &mut args));
            }
            let _ = write!(sql, " AND p.card = ?{} AND p.key = ?{}", args.len() + 1, args.len() + 2);
            let mut stmt = self.snapshot.prepare_cached(&sql)?;
            for prompt in held {
                let mut these = args.clone();
                these.push(Value::Blob(prompt.card.as_uuid().as_bytes().to_vec()));
                these.push(Value::Text(prompt.key.to_string()));
                let n: u32 = stmt.query_row(params_from_iter(these), |r| r.get(0))?;
                total += n;
            }
        }
        Ok(total)
    }

    /// Visit the session's prompts in order, after `from`, until `visit`
    /// returns false. Rows are read in growing batches, so a page that
    /// stops early reads little.
    fn walk(&self, from: Option<Place>, mut visit: impl FnMut(Row) -> Result<bool>) -> Result<()> {
        for &part in Part::of(self.query.mode) {
            let mut after = match from {
                Some(at) if at.part > part => continue,
                Some(at) if at.part == part => Some(at),
                _ => None,
            };
            let mut batch: u32 = 64;
            loop {
                let rows = self.batch(part, after, batch)?;
                let full = rows.len() == batch as usize;
                for row in rows {
                    after = Some(row.at);
                    if !visit(row)? {
                        return Ok(());
                    }
                }
                if !full {
                    break;
                }
                batch = (batch * 2).min(1_024);
            }
        }
        Ok(())
    }

    /// Up to `limit` prompts of `part` after `after`, in order.
    fn batch(&self, part: Part, after: Option<Place>, limit: u32) -> Result<Vec<Row>> {
        let mut args = Vec::new();
        let mut sql = format!(
            "SELECT {sort}, p.card, p.ord, p.key, {STORED_CARD} FROM prompts p JOIN cards k ON k.id = p.card
             WHERE k.kind IS NOT NULL AND {conditions}",
            sort = part.sort(),
            conditions = self.conditions(part, &mut args),
        );
        if let Some(at) = after {
            sql.push_str(&past(part, at, &mut args));
        }
        args.push(Value::Integer(i64::from(limit)));
        let _ = write!(sql, " ORDER BY {} LIMIT ?{}", part.order(), args.len());
        let mut stmt = self.snapshot.prepare_cached(&sql)?;
        let rows = stmt.query_map(params_from_iter(args), |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, Uuid>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                StoredCard::from_row(r, 4)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (sort, card, ord, key, stored) = row?;
            out.push(Row {
                at: Place { part, sort, card, ord },
                key: parse_key(&key)?,
                kind: kind_from_text(&stored.kind)?,
                stored,
            });
        }
        Ok(out)
    }

    /// What `row` asks in the session's mode, or `None` when the mode
    /// can't ask it.
    fn ask(&self, row: &Row) -> Result<Option<Asked>> {
        let answer = answer_of(row.kind, row.key, &row.stored.front, &row.stored.back);
        Ok(match self.query.mode {
            StudyMode::Flip | StudyMode::Cram => Some(Asked { answer, options: Vec::new() }),
            StudyMode::Typed | StudyMode::Match => {
                answer.map(|a| Asked { answer: Some(a), options: Vec::new() })
            }
            StudyMode::MultipleChoice => match answer {
                Some(right) => {
                    self.options(row, &right)?.map(|options| Asked { answer: Some(right), options })
                }
                None => None,
            },
        })
    }

    /// The right answer with three wrong ones, in an order fixed by the
    /// prompt: the card's own options first, then other answers from its
    /// deck, each reading differently from the rest. `None` when there
    /// aren't three.
    fn options(&self, row: &Row, right: &Answer) -> Result<Option<Vec<String>>> {
        let seed = seed_of(row.at.card, row.key);
        let mut keys = HashSet::from([answer_key(right)]);
        let mut wrong: Vec<String> = Vec::with_capacity(WRONG_OPTIONS + 1);
        let mut take = |answer: Answer, wrong: &mut Vec<String>| {
            if wrong.len() < WRONG_OPTIONS && keys.insert(answer_key(&answer)) {
                wrong.push(answer.text);
            }
        };
        if row.kind == CardKind::MultipleChoice {
            let own = list_from_json(&row.stored.choices)?;
            let first = usize::try_from(seed % (own.len().max(1) as u64)).unwrap_or(0);
            for choice in own[first..].iter().chain(&own[..first]) {
                if let Some(answer) = short_answer(&[choice]) {
                    take(answer, &mut wrong);
                }
            }
        }
        // The other parts of the same picture are the likeliest mistakes.
        if row.kind == CardKind::Picture {
            let own = names_in(&row.stored.front);
            let first = usize::try_from(seed % (own.len().max(1) as u64)).unwrap_or(0);
            for answer in own[first..].iter().chain(&own[..first]) {
                take(answer.clone(), &mut wrong);
            }
        }
        if wrong.len() < WRONG_OPTIONS {
            let mut looked = 0;
            self.others(row, seed, |answers| {
                for answer in answers {
                    take(answer, &mut wrong);
                    looked += 1;
                }
                looked += 1;
                wrong.len() == WRONG_OPTIONS || looked >= OPTION_LOOKS
            })?;
        }
        if wrong.len() < WRONG_OPTIONS {
            return Ok(None);
        }
        let place = usize::try_from((seed >> 32) % (WRONG_OPTIONS as u64 + 1)).unwrap_or(0);
        wrong.insert(place, right.text.clone());
        Ok(Some(wrong))
    }
}

impl Session<'_> {
    /// Hand `visit` the answers each other live card of `row`'s deck gives
    /// for `row`'s side, from a point fixed by `seed` round to the start, in
    /// id order, until it returns true. Once this read has looked for
    /// options for many prompts, each deck's answers are read once.
    fn others(&self, row: &Row, seed: u64, mut visit: impl FnMut(Vec<Answer>) -> bool) -> Result<()> {
        let start = Uuid::from_u64_pair(seed, seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let side = Side::of(row.key);
        self.searches.set(self.searches.get() + 1);
        if self.searches.get() > POOL_AFTER {
            let pool = self.pool(row.stored.deck, side)?;
            let first = pool.partition_point(|(id, _)| *id < start);
            for (id, answers) in pool[first..].iter().chain(&pool[..first]) {
                if *id != row.at.card && visit(answers.clone()) {
                    break;
                }
            }
            return Ok(());
        }
        for half in ["k.id >= ?2", "k.id < ?2"] {
            let sql = format!("{OTHER_CARDS} AND {half} ORDER BY k.id");
            let mut stmt = self.snapshot.prepare_cached(&sql)?;
            let mut rows = stmt.query(params![row.stored.deck, start])?;
            while let Some(r) = rows.next()? {
                let id: Uuid = r.get(0)?;
                if id == row.at.card {
                    continue;
                }
                let kind = kind_from_text(&r.get::<_, String>(1)?)?;
                let (front, back): (String, String) = (r.get(2)?, r.get(3)?);
                if visit(answers_like(side.key(), kind, &front, &back)) {
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    /// The answers each live card of `deck` gives for `side`, by id.
    fn pool(&self, deck: Uuid, side: Side) -> Result<Rc<Pool>> {
        if let Some(pool) = self.pools.borrow().get(&(deck, side)) {
            return Ok(Rc::clone(pool));
        }
        let mut stmt = self.snapshot.prepare_cached(&format!("{OTHER_CARDS} ORDER BY k.id"))?;
        let mut rows = stmt.query(params![deck])?;
        let mut pool = Vec::new();
        while let Some(r) = rows.next()? {
            let kind = kind_from_text(&r.get::<_, String>(1)?)?;
            let (front, back): (String, String) = (r.get(2)?, r.get(3)?);
            pool.push((r.get(0)?, answers_like(side.key(), kind, &front, &back)));
        }
        let pool = Rc::new(pool);
        self.pools.borrow_mut().insert((deck, side), Rc::clone(&pool));
        Ok(pool)
    }
}

/// SQL for the live cards of the deck `?1` that options are read from.
const OTHER_CARDS: &str = "SELECT k.id, k.kind, k.front, k.back FROM cards k WHERE k.deck = ?1 AND k.live = 1 AND k.kind IS NOT NULL";

/// The answers another card gives that could stand beside the answer to a
/// prompt `key`: its own answer to the same side, or its clozes'.
fn answers_like(key: PromptKey, kind: CardKind, front: &str, back: &str) -> Vec<Answer> {
    match (key, kind) {
        (PromptKey::Cloze(_), CardKind::Cloze) => kata_render::all_cloze_answers(front)
            .values()
            .take(CLOZES_LOOKED_AT)
            .filter_map(|places| cloze_answer(places))
            .collect(),
        (PromptKey::Cloze(_), CardKind::Picture) => {
            names_in(front).into_iter().take(CLOZES_LOOKED_AT).collect()
        }
        (PromptKey::Cloze(_), _) => Vec::new(),
        (key, kind) => answer_of(kind, key, front, back).into_iter().collect(),
    }
}

/// The answers a picture card's boxes give, question by question.
fn names_in(front: &str) -> Vec<Answer> {
    let picture = Picture::read(front);
    let mut names: BTreeMap<NonZeroU16, Vec<&str>> = BTreeMap::new();
    for shape in picture.boxes.iter().filter(|b| !b.name.is_empty()) {
        for number in &shape.numbers {
            let asked = names.entry(*number).or_default();
            if !asked.contains(&shape.name.as_str()) {
                asked.push(&shape.name);
            }
        }
    }
    names.values().filter_map(|asked| named(asked)).collect()
}

/// A number fixed by the prompt (64-bit FNV-1a of its card and key), so a
/// prompt's options come out the same every time, on every device.
fn seed_of(card: Uuid, key: PromptKey) -> u64 {
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    for byte in card.as_bytes().iter().copied().chain(key.to_string().into_bytes()) {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01B3);
    }
    hash
}

/// SQL restricting the prompt `alias` to `scope` (a deck and every deck
/// under it), adding its value to `args`.
fn scope_sql(alias: &str, scope: Scope, args: &mut Vec<Value>) -> String {
    match scope {
        Scope::All => String::new(),
        Scope::Deck(deck) => {
            args.push(Value::Blob(deck.as_uuid().as_bytes().to_vec()));
            format!(" AND {alias}.deck IN ({})", super::tree::subtree_sql(&format!("?{}", args.len())))
        }
    }
}

/// SQL for the cards with a prompt whose first review (not undone) came in
/// the day, from its start (parameter `?{start}`) up to its end (`?{end}`):
/// the cards begun today. One first answered on a clock a day fast is begun
/// on the day its answer is dated, so takes no slot today. A card learned on
/// another day is begun again when a new side of it is first answered, so
/// it takes one of today's slots like any other.
pub(super) fn begun_today(start: usize, end: usize) -> String {
    format!(
        "SELECT DISTINCT t.card FROM (SELECT DISTINCT r.card AS card, r.key AS key FROM reviews r INDEXED BY reviews_by_time
           WHERE r.at >= ?{start} AND r.at < ?{end} AND {NOT_RETRACTED}) t
         WHERE NOT EXISTS (SELECT 1 FROM reviews r
           WHERE r.card = t.card AND r.key = t.key AND r.at < ?{start} AND {NOT_RETRACTED})"
    )
}

/// Where the card `card` stands now.
fn card_state(snapshot: &Transaction<'_>, now: i64, card: Uuid) -> Result<CardState> {
    let sql = format!("SELECT {STATE_OF_K} FROM cards k WHERE k.id = ?2");
    let state: String = snapshot.prepare_cached(&sql)?.query_row(params![now, card], |r| r.get(0))?;
    CardState::from_text(&state)
        .ok_or_else(|| CoreError::InvalidInput(format!("unknown card state {state:?}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_today_cursor_reads_back() {
        let cursor = TodayCursor { start_ms: -5, given: 7 };
        assert_eq!(TodayCursor::decode(&cursor.encode()).unwrap(), cursor);
        let mut untagged = cursor.encode();
        untagged.replace_range(0..2, "55");
        assert!(matches!(TodayCursor::decode(&untagged), Err(CoreError::BadCursor)), "the tag is checked");
        let flip = Cursor {
            start_ms: 0,
            given: 0,
            at: Place { part: Part::Due, sort: 0, card: Uuid::nil(), ord: 0 },
        };
        assert!(matches!(TodayCursor::decode(&flip.encode()), Err(CoreError::BadCursor)));
        assert!(matches!(Cursor::decode(&cursor.encode()), Err(CoreError::BadCursor)));
    }

    #[test]
    fn a_cursor_reads_back() {
        let cursor = Cursor {
            start_ms: -5,
            given: 7,
            at: Place { part: Part::Seen, sort: i64::MIN, card: Uuid::from_u128(9), ord: 3 },
        };
        assert_eq!(Cursor::decode(&cursor.encode()).unwrap(), cursor);
        let mut bad = cursor.encode();
        bad.replace_range(24..26, "03");
        assert!(matches!(Cursor::decode(&bad), Err(CoreError::BadCursor)), "no fourth part");
    }

    /// Every prompt's options, from a read that has made `searches` option
    /// searches already.
    fn all_options(lib: &Library, query: &StudyQuery, searches: usize) -> Vec<Option<Vec<String>>> {
        let snapshot = lib.read_snapshot().unwrap();
        let session = Session {
            snapshot: &snapshot,
            query,
            start_ms: lib.wall.now_ms(),
            new_per_day: NEW_PER_DAY,
            searches: Cell::new(searches),
            pools: RefCell::new(HashMap::new()),
        };
        let mut out = Vec::new();
        session
            .walk(None, |row| {
                let right = answer_of(row.kind, row.key, &row.stored.front, &row.stored.back);
                out.push(match right {
                    Some(right) => session.options(&row, &right).unwrap(),
                    None => None,
                });
                Ok(true)
            })
            .unwrap();
        out
    }

    #[test]
    fn options_read_once_for_the_deck_are_the_ones_looked_up() {
        let lib_clock = crate::clock::ManualClock::new(1_764_800_000_000);
        let mut lib = Library::open_in_memory(Box::new(lib_clock)).unwrap();
        let deck = lib.create_deck("D", None).unwrap();
        let other = lib.create_deck("E", None).unwrap();
        let card = |kind, front: String, back: String| crate::model::NewCard {
            kind,
            front,
            back,
            extra: String::new(),
            tags: vec![],
        };
        let cards = (0..90)
            .map(|i| match i % 6 {
                0 => card(CardKind::Reversed, format!("F{}", i % 11), format!("B{}", i % 13)),
                1 => card(CardKind::Cloze, format!("{{{{c1::x{}}}}} {{{{c2::y{i}}}}}", i % 4), String::new()),
                2 => card(CardKind::MultipleChoice, format!("Q{i}"), format!("A{}", i % 5)),
                3 => card(CardKind::Basic, "Long".into(), "z".repeat(61)),
                _ => card(CardKind::Basic, format!("Q{i}"), format!("a{}", i % 7)),
            })
            .collect();
        let ids = lib.add_cards(deck, cards).unwrap();
        lib.add_cards(other, (0..5).map(|i| card(CardKind::Basic, "Q".into(), format!("E{i}"))).collect())
            .unwrap();
        lib.edit_card(ids[2], vec![crate::event::CardField::Choices(vec!["A1".into(), "Other".into()])])
            .unwrap();
        lib.delete(crate::event::EntityRef::Card(ids[4])).unwrap();
        let query = StudyQuery {
            scope: Scope::All,
            mode: StudyMode::MultipleChoice,
            day: Day::utc(0),
            cards: None,
            ask: Ask::Today,
        };
        let looked_up = all_options(&lib, &query, 0);
        let read_once = all_options(&lib, &query, POOL_AFTER);
        assert!(looked_up.len() > POOL_AFTER, "the first read also reaches the deck's answers");
        assert!(looked_up.iter().filter(|o| o.is_some()).count() > 50);
        assert!(looked_up.iter().any(Option::is_none));
        assert_eq!(looked_up, read_once);
    }

    #[test]
    fn the_seed_is_fixed() {
        // Pinned: options must come out the same on every device and build.
        assert_eq!(seed_of(Uuid::nil(), PromptKey::Front), 0x56F5_5CA8_D5AA_5A78);
    }
}
