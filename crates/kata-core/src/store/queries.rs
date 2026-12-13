// SPDX-License-Identifier: AGPL-3.0-or-later
//! Read models.

use std::fmt::Write as _;
use std::num::NonZeroU16;

use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params, params_from_iter};
use serde::Serialize;
use uuid::Uuid;

use super::Library;
use super::apply::{DECK_IS_LIVE, NOT_RETRACTED};
use super::codec::{kind_from_text, list_from_json};
use super::render::{self, CardHtml, CardText};
use crate::day::Day;
use crate::error::{CoreError, Result};
use crate::ids::{CardId, CollectionId, DeckId, PromptKey, PromptRef};
use crate::model::CardKind;
use crate::scheduler::{Memory, PromptSchedule};

/// Everything about one card, with the schedule of each prompt it asks now.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct CardDetail {
    pub id: CardId,
    pub deck: DeckId,
    pub kind: CardKind,
    pub front: String,
    pub back: String,
    pub extra: String,
    pub tags: Vec<String>,
    pub suspended: bool,
    pub choices: Vec<String>,
    /// The fields as safe HTML, ready to show.
    pub front_html: String,
    pub back_html: String,
    pub extra_html: String,
    pub choices_html: Vec<String>,
    /// Cloze numbers on the front that sit where they can't be hidden (an
    /// image's alt text, a link address). Their prompts still exist; the
    /// editor warns about them.
    pub unhideable_clozes: Vec<NonZeroU16>,
    /// Active prompts in card order: front, back, then clozes by number.
    pub prompts: Vec<(PromptKey, PromptSchedule)>,
}

/// A live deck with its counts. Counts leave out suspended cards, and are
/// the deck's own: the decks inside it are counted on their own lines.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeckSummary {
    pub id: DeckId,
    pub name: String,
    /// Its top deck's collection (decision 116); `None` for none, or one
    /// deleted.
    pub collection: Option<CollectionId>,
    /// The deck it sits inside, as worked out (decision 115); `None` at the top.
    pub parent: Option<DeckId>,
    /// Archived itself (a deck above it may be archived too).
    pub archived: bool,
    /// Archived itself, under an archived deck, or in an archived collection.
    pub hidden: bool,
    /// When one of its cards was last answered (an answer undone aside), or
    /// `None` if never.
    pub last_studied: Option<i64>,
    /// When it or one of its cards was last changed.
    pub changed: i64,
    /// When the deck's next prompt comes due, once none is due now: a
    /// resting deck says when it comes round again. `None` while something
    /// is due, or with nothing scheduled.
    pub next_due: Option<i64>,
    /// Active prompts due now: the reviews waiting.
    pub due: u32,
    /// Cards with a prompt due now, as Browse's due filter counts them.
    pub due_cards: u32,
    /// Active prompts never reviewed.
    pub new: u32,
    /// Cards in the deck, suspended ones included.
    pub total: u32,
    /// Cards not suspended, by how far along they are (due or not): every
    /// one is exactly one of these three.
    pub mastered: u32,
    pub learning: u32,
    pub unreviewed: u32,
    /// Reviews of the deck's cards on the day, less any undone.
    pub reviewed_today: u32,
    /// New cards Review due on this deck begins today: its first cards with
    /// a prompt never reviewed (oldest first, none begun today), as many as
    /// the day's slots left, less any that are due, which count as due.
    pub new_cards: u32,
    /// Cards begun today with a prompt still new and none due: Review due
    /// asks their new prompts without a slot.
    pub started_cards: u32,
    /// As `new_cards`, when every deck is reviewed: the slots go to the
    /// library's oldest cards, so this is the deck's share of them.
    pub new_taken: u32,
    /// New cards Review due may still begin today, across the library
    /// (the same for every deck): the new cards a day less those begun today.
    pub new_left: u32,
    /// The language new code blocks start in, or empty for none.
    pub code_language: String,
    /// Assessment dates, `YYYY-MM-DD`, in order.
    pub assessments: Vec<String>,
    /// Every card in the deck is nice to learn.
    pub nice: bool,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct CollectionSummary {
    pub id: CollectionId,
    pub name: String,
}

/// Where to look for the next prompt.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scope {
    All,
    Deck(DeckId),
}

/// What the review screen needs to ask one prompt.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptView {
    pub prompt: PromptRef,
    pub deck: DeckId,
    pub kind: CardKind,
    pub front: String,
    pub back: String,
    pub extra: String,
    pub choices: Vec<String>,
    /// The fields as safe HTML, ready to show.
    pub front_html: String,
    pub back_html: String,
    pub extra_html: String,
    pub choices_html: Vec<String>,
}

/// One line of a deck's card list.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct CardRow {
    pub id: CardId,
    pub kind: CardKind,
    pub front: String,
    pub suspended: bool,
}

/// The columns of the card `k` a prompt's view is built from, in
/// [`StoredCard`]'s order.
pub(super) const STORED_CARD: &str = "k.deck, k.kind, k.front, k.back, k.extra, k.choices";

/// A card's columns as stored, before decoding.
pub(super) struct StoredCard {
    pub deck: Uuid,
    pub kind: String,
    pub front: String,
    pub back: String,
    pub extra: String,
    pub choices: String,
}

impl StoredCard {
    /// Read from [`STORED_CARD`]'s columns, starting at column `at`.
    pub(super) fn from_row(r: &Row<'_>, at: usize) -> rusqlite::Result<Self> {
        Ok(Self {
            deck: r.get(at)?,
            kind: r.get(at + 1)?,
            front: r.get(at + 2)?,
            back: r.get(at + 3)?,
            extra: r.get(at + 4)?,
            choices: r.get(at + 5)?,
        })
    }
}

/// SQL for "prompt `p` can be asked": the card asks it now, and the card is
/// live and not suspended (copied onto the prompt by apply).
pub(super) const ASKABLE: &str = "p.active = 1 AND p.studyable = 1";

impl Library {
    /// Begin a read that sees one moment of the file: until the snapshot is
    /// dropped, every statement through it reads the same committed state,
    /// whatever another program commits meanwhile. Dropping it ends the
    /// read; it never writes.
    pub(super) fn read_snapshot(&self) -> Result<Transaction<'_>> {
        Ok(self.conn.unchecked_transaction()?)
    }

    /// Decode a card's stored kind and choices, and return them with its
    /// HTML (cached, or rendered on the fly). The text is front, back,
    /// extra, read through `snapshot`, which the HTML is read through too,
    /// so both come from one revision of the card.
    fn decode_with_html(
        &self,
        snapshot: &Transaction<'_>,
        id: Uuid,
        kind: &str,
        choices: &str,
        [front, back, extra]: [&str; 3],
    ) -> Result<(CardKind, Vec<String>, CardHtml)> {
        let kind = kind_from_text(kind)?;
        let choices = list_from_json(choices)?;
        let html = render::load(
            snapshot,
            &self.renderer,
            id,
            &CardText { kind, front, back, extra, choices: &choices },
        )?;
        Ok((kind, choices, html))
    }

    /// A live, complete card. A card whose creating event hasn't arrived yet
    /// (only a later edit has) is not complete.
    ///
    /// # Errors
    /// Database or decoding errors.
    pub fn card(&self, id: CardId) -> Result<Option<CardDetail>> {
        let snapshot = self.read_snapshot()?;
        let row = snapshot
            .prepare_cached(
                "SELECT deck, kind, front, back, extra, tags, suspended, choices FROM cards
                 WHERE id = ?1 AND live = 1 AND deck IS NOT NULL AND kind IS NOT NULL",
            )?
            .query_row(params![id.as_uuid()], |r| {
                Ok((
                    r.get::<_, Uuid>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, bool>(6)?,
                    r.get::<_, String>(7)?,
                ))
            })
            .optional()?;
        let Some((deck, kind, front, back, extra, tags, suspended, choices)) = row else {
            return Ok(None);
        };
        let mut stmt = snapshot.prepare_cached(&format!(
            "SELECT key, {SCHEDULE_COLUMNS} FROM prompts WHERE card = ?1 AND active = 1 ORDER BY ord"
        ))?;
        let mut prompts = Vec::new();
        for row in
            stmt.query_map(params![id.as_uuid()], |r| Ok((r.get::<_, String>(0)?, schedule_from_row(r, 1)?)))?
        {
            let (key, schedule) = row?;
            prompts.push((parse_key(&key)?, schedule));
        }
        let (kind, choices, html) =
            self.decode_with_html(&snapshot, id.as_uuid(), &kind, &choices, [&front, &back, &extra])?;
        Ok(Some(CardDetail {
            id,
            deck: DeckId::from_uuid(deck),
            kind,
            front,
            back,
            extra,
            tags: list_from_json(&tags)?,
            suspended,
            choices,
            front_html: html.front,
            back_html: html.back,
            extra_html: html.extra,
            choices_html: html.choices,
            unhideable_clozes: html.unhideable,
            prompts,
        }))
    }

    /// Live decks that aren't hidden, in tree order (each before the decks
    /// inside it, the order card lists use), with due, new and total counts, how far along
    /// their cards are, and how many reviews they had on the user's `day`.
    ///
    /// # Errors
    /// Database errors.
    pub fn decks(&self, day: &Day) -> Result<Vec<DeckSummary>> {
        self.deck_summaries(day, false)
    }

    /// The live decks [`Library::decks`] leaves out: archived, inside an
    /// archived deck, or in an archived collection; in tree order. For a
    /// deck page and Browse to name and mark them.
    ///
    /// # Errors
    /// Database errors.
    pub fn hidden_decks(&self, day: &Day) -> Result<Vec<DeckSummary>> {
        self.deck_summaries(day, true)
    }

    fn deck_summaries(&self, day: &Day, hidden: bool) -> Result<Vec<DeckSummary>> {
        let now = self.wall.now_ms();
        let begun = super::study::begun_today(2, 4);
        // A card that takes a slot but is due counts as due, not as new.
        // Checked card by card: only the few cards in the slots are checked.
        let not_due = |card: &str| {
            format!(
                "NOT EXISTS (SELECT 1 FROM prompts s WHERE s.card = {card} AND s.active = 1 AND s.studyable = 1 AND s.due <= ?1)"
            )
        };
        let (due_c, due_p, due_t) = (not_due("c.card"), not_due("p.card"), not_due("t.card"));
        let sql = format!(
            "WITH groups AS (
               SELECT deck, suspended, progress, COUNT(*) AS n
               FROM cards INDEXED BY cards_by_progress
               WHERE live = 1 GROUP BY deck, suspended, progress
             ),
             progress AS (
               SELECT deck, SUM(n) AS total,
                 SUM(CASE WHEN suspended = 0 AND progress = 'mastered' THEN n ELSE 0 END) AS mastered,
                 SUM(CASE WHEN suspended = 0 AND progress = 'learning' THEN n ELSE 0 END) AS learning,
                 SUM(CASE WHEN suspended = 0 AND progress = 'new' THEN n ELSE 0 END) AS unreviewed
               FROM groups GROUP BY deck
             ),
             today AS (
               SELECT k.deck AS deck, COUNT(*) AS reviews
               FROM reviews r JOIN cards k ON k.id = r.card
               WHERE r.at >= ?2 AND r.at < ?4 AND {NOT_RETRACTED} GROUP BY k.deck
             ),
             begun AS MATERIALIZED ({begun}),
             -- New cards the library may still begin today.
             slots AS MATERIALIZED (SELECT MAX(0, ?3 - COUNT(*)) AS n FROM begun),
             -- The day's slots left, given to the library's oldest cards that need one.
             taken AS MATERIALIZED (
               SELECT t.deck AS deck, COUNT(*) AS n FROM (
                 SELECT DISTINCT p.card AS card, p.deck AS deck FROM prompts p INDEXED BY prompts_to_study
                 WHERE {ASKABLE} AND p.due IS NULL AND p.card NOT IN begun
                 ORDER BY p.card LIMIT (SELECT n FROM slots)
               ) t WHERE {due_t} GROUP BY t.deck
             ),
             started AS MATERIALIZED (
               SELECT p.deck AS deck, COUNT(DISTINCT p.card) AS n FROM begun b CROSS JOIN prompts p ON p.card = b.card
               WHERE {ASKABLE} AND p.due IS NULL AND {due_p}
               GROUP BY p.deck
             )
             SELECT d.id, d.name, c.id, d.tree_parent, d.archived, d.hidden,
               (SELECT MAX(k.studied) FROM cards k INDEXED BY cards_by_deck_studied WHERE k.deck = d.id AND k.studied IS NOT NULL),
               MAX(d.edited, COALESCE((SELECT MAX(k.edited) FROM cards k INDEXED BY cards_by_deck_edited WHERE k.deck = d.id), 0)),
               (SELECT COUNT(*) FROM prompts p WHERE p.deck = d.id AND {ASKABLE} AND p.due <= ?1),
               (SELECT COUNT(DISTINCT p.card) FROM prompts p WHERE p.deck = d.id AND {ASKABLE} AND p.due <= ?1),
               (SELECT COUNT(*) FROM prompts p WHERE p.deck = d.id AND {ASKABLE} AND p.due IS NULL),
               (SELECT COUNT(*) FROM (SELECT DISTINCT p.card AS card FROM prompts p INDEXED BY prompts_to_study_by_deck
                  WHERE p.deck = d.id AND {ASKABLE} AND p.due IS NULL AND p.card NOT IN begun
                  ORDER BY p.card LIMIT (SELECT n FROM slots)) c WHERE {due_c}),
               COALESCE(s.n, 0), COALESCE(n.n, 0),
               COALESCE(g.total, 0), COALESCE(g.mastered, 0), COALESCE(g.learning, 0), COALESCE(g.unreviewed, 0),
               COALESCE(t.reviews, 0), (SELECT n FROM slots), d.code_language, d.assessments, d.nice,
               (SELECT MIN(p.due) FROM prompts p INDEXED BY prompts_to_study_by_deck
                  WHERE p.deck = d.id AND {ASKABLE} AND p.due IS NOT NULL)
             FROM decks d LEFT JOIN collections c ON c.id = d.tree_collection AND c.live = 1
               LEFT JOIN progress g ON g.deck = d.id
               LEFT JOIN today t ON t.deck = d.id
               LEFT JOIN started s ON s.deck = d.id
               LEFT JOIN taken n ON n.deck = d.id
             WHERE {DECK_IS_LIVE} AND d.hidden = ?5
             ORDER BY d.path_key, d.id"
        );
        let mut stmt = self.conn.prepare_cached(&sql)?;
        let new_per_day = super::settings::workload_of(&self.conn)?.new_per_day;
        let rows = stmt.query_map(params![now, day.start_ms(), new_per_day, day.end_ms(), hidden], |r| {
            Ok(DeckSummary {
                id: DeckId::from_uuid(r.get(0)?),
                name: r.get(1)?,
                collection: r.get::<_, Option<Uuid>>(2)?.map(CollectionId::from_uuid),
                parent: r.get::<_, Option<Uuid>>(3)?.map(DeckId::from_uuid),
                archived: r.get(4)?,
                hidden: r.get(5)?,
                last_studied: r.get(6)?,
                changed: r.get(7)?,
                next_due: if r.get::<_, u32>(8)? == 0 { r.get(23)? } else { None },
                due: r.get(8)?,
                due_cards: r.get(9)?,
                new: r.get(10)?,
                new_cards: r.get(11)?,
                started_cards: r.get(12)?,
                new_taken: r.get(13)?,
                total: r.get(14)?,
                mastered: r.get(15)?,
                learning: r.get(16)?,
                unreviewed: r.get(17)?,
                reviewed_today: r.get(18)?,
                new_left: r.get(19)?,
                code_language: r.get(20)?,
                assessments: serde_json::from_str(&r.get::<_, String>(21)?).map_err(|e| {
                    rusqlite::Error::FromSqlConversionFailure(21, rusqlite::types::Type::Text, Box::new(e))
                })?,
                nice: r.get(22)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Live collections that aren't archived, by name, ignoring case as
    /// decks do. An archived one is listed by [`Library::archived`].
    ///
    /// # Errors
    /// Database errors.
    pub fn collections(&self) -> Result<Vec<CollectionSummary>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, name FROM collections WHERE live = 1 AND archived = 0 ORDER BY kata_sort_key(name), id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(CollectionSummary { id: CollectionId::from_uuid(r.get(0)?), name: r.get(1)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The prompt to ask next: the most overdue prompt that is due now, or
    /// else the first new prompt (by card, then card order).
    ///
    /// # Errors
    /// Database or decoding errors.
    pub fn next_prompt(&self, scope: Scope) -> Result<Option<PromptView>> {
        let now = self.wall.now_ms();
        let snapshot = self.read_snapshot()?;
        // One statement per scope and kind, with no optional terms, so each
        // walks its index in order and stops at the first row.
        let pick = |due: bool| -> Result<Option<(Uuid, String)>> {
            let mut args: Vec<Value> = Vec::new();
            let mut sql = format!("SELECT p.card, p.key FROM prompts p WHERE {ASKABLE}");
            if let Scope::Deck(deck) = scope {
                args.push(Value::Blob(deck.as_uuid().as_bytes().to_vec()));
                let _ =
                    write!(sql, " AND p.deck IN ({})", super::tree::subtree_sql(&format!("?{}", args.len())));
            }
            if due {
                args.push(Value::Integer(now));
                let _ = write!(sql, " AND p.due <= ?{} ORDER BY p.due, p.card, p.ord LIMIT 1", args.len());
            } else {
                sql.push_str(" AND p.due IS NULL ORDER BY p.card, p.ord LIMIT 1");
            }
            Ok(snapshot
                .prepare_cached(&sql)?
                .query_row(params_from_iter(args), |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()?)
        };
        let found = match pick(true)? {
            Some(found) => Some(found),
            None => pick(false)?,
        };
        let Some((card, key)) = found else { return Ok(None) };
        let stored = snapshot
            .prepare_cached(&format!("SELECT {STORED_CARD} FROM cards k WHERE k.id = ?1"))?
            .query_row(params![card], |r| StoredCard::from_row(r, 0))?;
        Ok(Some(self.prompt_view(&snapshot, card, parse_key(&key)?, stored)?))
    }

    /// The view of prompt `key` of `card`, whose columns are `stored`, read
    /// through `snapshot` (as its HTML is).
    pub(super) fn prompt_view(
        &self,
        snapshot: &Transaction<'_>,
        card: Uuid,
        key: PromptKey,
        stored: StoredCard,
    ) -> Result<PromptView> {
        let StoredCard { deck, kind, front, back, extra, choices } = stored;
        let (kind, choices, html) =
            self.decode_with_html(snapshot, card, &kind, &choices, [&front, &back, &extra])?;
        Ok(PromptView {
            prompt: PromptRef { card: CardId::from_uuid(card), key },
            deck: DeckId::from_uuid(deck),
            kind,
            front,
            back,
            extra,
            choices,
            front_html: html.front,
            back_html: html.back,
            extra_html: html.extra,
            choices_html: html.choices,
        })
    }

    /// Up to `limit` of a deck's live cards, by id, starting after `after`.
    /// Pass the last id of one page as `after` to get the next.
    ///
    /// # Errors
    /// Database or decoding errors.
    pub fn cards_page(&self, deck: DeckId, after: Option<CardId>, limit: u32) -> Result<Vec<CardRow>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, kind, front, suspended FROM cards
             WHERE deck = ?1 AND live = 1 AND kind IS NOT NULL AND (?2 IS NULL OR id > ?2)
             ORDER BY id LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![deck.as_uuid(), after.map(|a| a.as_uuid()), limit], |r| {
            Ok((r.get::<_, Uuid>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, bool>(3)?))
        })?;
        let mut page = Vec::new();
        for row in rows {
            let (id, kind, front, suspended) = row?;
            page.push(CardRow { id: CardId::from_uuid(id), kind: kind_from_text(&kind)?, front, suspended });
        }
        Ok(page)
    }

    /// Whether the card asks this prompt now.
    pub(super) fn prompt_active(&self, prompt: PromptRef) -> Result<bool> {
        let active: Option<bool> = self
            .conn
            .prepare_cached("SELECT active FROM prompts WHERE card = ?1 AND key = ?2")?
            .query_row(params![prompt.card.as_uuid(), prompt.key.to_string()], |r| r.get(0))
            .optional()?;
        Ok(active == Some(true))
    }

    /// A prompt's stored schedule.
    pub(super) fn schedule(&self, prompt: PromptRef) -> Result<Option<PromptSchedule>> {
        schedule_in(&self.conn, prompt)
    }
}

/// A prompt's stored schedule, as `conn` reads it: inside a write not yet
/// committed, what that write leaves.
pub(super) fn schedule_in(conn: &Connection, prompt: PromptRef) -> Result<Option<PromptSchedule>> {
    Ok(conn
        .prepare_cached(&format!("SELECT {SCHEDULE_COLUMNS} FROM prompts WHERE card = ?1 AND key = ?2"))?
        .query_row(params![prompt.card.as_uuid(), prompt.key.to_string()], |r| schedule_from_row(r, 0))
        .optional()?)
}

const SCHEDULE_COLUMNS: &str = "due, last_review, reps, lapses, stability, difficulty, stability_fast";

/// Reads [`SCHEDULE_COLUMNS`] starting at column `at`.
#[allow(
    clippy::cast_possible_truncation,
    reason = "memory values were stored from f32, so they round-trip exactly"
)]
fn schedule_from_row(r: &Row<'_>, at: usize) -> rusqlite::Result<PromptSchedule> {
    let stability: Option<f64> = r.get(at + 4)?;
    let difficulty: Option<f64> = r.get(at + 5)?;
    let stability_fast: Option<f64> = r.get(at + 6)?;
    let memory = match (stability, difficulty, stability_fast) {
        (Some(s), Some(d), Some(f)) => {
            Some(Memory { stability: s as f32, difficulty: d as f32, stability_fast: f as f32 })
        }
        _ => None,
    };
    Ok(PromptSchedule {
        memory,
        due_ms: r.get(at)?,
        last_review_ms: r.get(at + 1)?,
        reps: r.get(at + 2)?,
        lapses: r.get(at + 3)?,
    })
}

pub(super) fn parse_key(text: &str) -> Result<PromptKey> {
    text.parse().map_err(|_| CoreError::InvalidInput(format!("stored prompt key {text:?} is malformed")))
}

#[cfg(test)]
mod tests {
    use rusqlite::Connection;

    use super::*;
    use crate::clock::ManualClock;

    /// A read snapshot sees one moment of the file: a commit by another
    /// program after its first read stays out of it, so a card's text and
    /// its HTML are read from one revision (found by review: they could
    /// come from two).
    #[test]
    fn a_read_snapshot_sees_one_moment() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.kata");
        let lib = Library::open(&path, Box::new(ManualClock::new(0))).unwrap();
        let id = Uuid::from_u128(1);
        lib.conn
            .execute("INSERT INTO cards (id, kind, front) VALUES (?1, 'basic', 'old')", params![id])
            .unwrap();
        let front = |conn: &Connection| -> String {
            conn.query_row("SELECT front FROM cards WHERE id = ?1", params![id], |r| r.get(0)).unwrap()
        };
        let snapshot = lib.read_snapshot().unwrap();
        assert_eq!(front(&snapshot), "old");
        Connection::open(&path)
            .unwrap()
            .execute("UPDATE cards SET front = 'new' WHERE id = ?1", params![id])
            .unwrap();
        assert_eq!(front(&snapshot), "old", "the other program's commit shows inside the snapshot");
        drop(snapshot);
        assert_eq!(front(&lib.conn), "new");
    }
}
