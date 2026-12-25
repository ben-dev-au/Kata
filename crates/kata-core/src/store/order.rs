// SPDX-License-Identifier: AGPL-3.0-or-later
//! Lists of cards sorted by something other than where each card sits.
//!
//! The whole order is worked out once, when a list opens or its first page
//! is read again, and kept: 16 bytes a card, for the latest list only. Its
//! pages are then read by row number, so scrolling costs the same however
//! the cards are sorted. It is worked out again once anything in the file
//! has changed, or once a card has come due in a list picked by where cards
//! stand (measured on 35,000 cards: 13 to 38 ms).

use std::ops::Range;

use kata_render::blank_clozes;
use rusqlite::functions::FunctionFlags;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, Transaction, params_from_iter};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::Library;
use super::codec::kind_from_text;
use super::fold::sort_key;
use super::search::{BrowsePage, BrowseQuery, Filter, Start, StoredRow, first_line, front_of_k, row_columns};
use crate::error::{CoreError, Result};
use crate::model::CardKind;

/// What a list of cards can be sorted by.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortKey {
    /// When the card was added, the oldest first.
    Added,
    /// When it is next asked, the soonest first.
    Due,
    /// When it was last answered, the longest ago first.
    Studied,
    /// How long it is likely to be remembered, the shortest first.
    Known,
    /// Its question as a list shows it, A to Z.
    Question,
}

/// How a list is sorted: by `key`, or the other way round. A card with
/// nothing to sort by (never studied, or with no question) goes last
/// either way.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CardSort {
    pub key: SortKey,
    #[serde(default)]
    pub reversed: bool,
}

/// SQL for when the card `k` is next asked: its soonest prompt due, or
/// null when none is (never studied, suspended, or in an archived deck).
pub(super) const DUE_OF_K: &str = "(SELECT MIN(p.due) FROM prompts p
    WHERE p.card = k.id AND p.active = 1 AND p.studyable = 1)";

/// SQL for the days the card `k` is likely to be remembered, by its
/// weakest prompt (as mastering it goes by); null when never studied, and 0
/// while a prompt of it is still to be asked.
pub(super) const KNOWN_OF_K: &str = "CASE WHEN k.reviewed > 0 THEN (SELECT MIN(
      CASE WHEN p.last_review IS NULL THEN 0.0 ELSE IFNULL(p.stability, 0.0) END)
    FROM prompts p WHERE p.card = k.id AND p.active = 1) END";

impl SortKey {
    fn sql(self) -> String {
        match self {
            Self::Added => "k.added".into(),
            Self::Due => DUE_OF_K.into(),
            Self::Studied => "k.studied".into(),
            Self::Known => KNOWN_OF_K.into(),
            Self::Question => format!("kata_question(k.kind, {})", front_of_k()),
        }
    }
}

/// The file as it was when an order was worked out: changes by other
/// connections, then this one's own.
type Version = (i64, u64);

/// The latest sorted list's order, and what it is of.
pub(super) struct KeptOrder {
    query: BrowseQuery,
    version: Version,
    /// When it was worked out, and when time alone may next change it.
    holds: Range<i64>,
    ids: Vec<Uuid>,
}

/// Marks a sorted list's position; no other list's starts so.
const POSITION: &str = "row:";

fn position(text: &str) -> Result<usize> {
    let digits = text.strip_prefix(POSITION).ok_or(CoreError::BadCursor)?;
    let row: u32 = digits.parse().map_err(|_| CoreError::BadCursor)?;
    // Only as one is written: no sign, no leading zero.
    if row.to_string() != digits {
        return Err(CoreError::BadCursor);
    }
    usize::try_from(row).map_err(|_| CoreError::BadCursor)
}

impl Library {
    /// A page of the cards `query` matches, sorted as it asks.
    pub(super) fn sorted_page(
        &self,
        query: &BrowseQuery,
        sort: CardSort,
        start: Start<'_>,
        limit: u32,
    ) -> Result<BrowsePage> {
        let (from, counted) = match start {
            Start::After(None) => (0, true),
            Start::After(Some(text)) => (position(text)?, false),
            Start::At(index) => (usize::try_from(index).unwrap_or(usize::MAX), true),
        };
        let snapshot = self.read_snapshot()?;
        let version = version(&snapshot)?;
        let mut kept = self.order.borrow_mut();
        // One instant for the cards picked and what their rows say.
        let now = self.now_ms();
        // Scrolling on keeps the order it began with, so a card that comes
        // due meanwhile moves no row past the screen. A list read from its
        // top or by row number, with its count, is as things stand now.
        let current = kept.as_ref().is_some_and(|k| {
            k.version == version && k.query == *query && (!counted || k.holds.contains(&now))
        });
        if !current {
            // Let the old order go first, so two are never held.
            *kept = None;
            let ids = order(&snapshot, &Filter::new(query, now), sort)?;
            let until = if query.states.is_some() { next_due(&snapshot, now)? } else { i64::MAX };
            *kept = Some(KeptOrder { query: query.clone(), version, holds: now..until, ids });
        }
        let ids = kept.as_ref().map_or(&[][..], |k| &k.ids);
        let end = from.saturating_add(limit as usize).min(ids.len());
        let shown = ids.get(from..end).unwrap_or_default();
        let mut stmt = snapshot.prepare_cached(&format!(
            "SELECT k.id, k.deck, k.kind, {front}, x'', {columns} FROM cards k WHERE k.id = ?2",
            front = front_of_k(),
            columns = row_columns(),
        ))?;
        let rows = shown
            .iter()
            .map(|id| {
                let row = stmt.query_row(rusqlite::params![now, id], StoredRow::read)?;
                Ok(row.without_answers()?.decode()?.0)
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(BrowsePage {
            total: counted.then(|| u32::try_from(ids.len()).unwrap_or(u32::MAX)),
            rows,
            next: (end < ids.len() && !shown.is_empty()).then(|| format!("{POSITION}{end}")),
        })
    }
}

fn version(snapshot: &Transaction<'_>) -> Result<Version> {
    let others = snapshot.pragma_query_value(None, "data_version", |r| r.get(0))?;
    Ok((others, snapshot.total_changes()))
}

/// When a prompt next comes due after `now`: until then, no card's state
/// changes by itself.
fn next_due(snapshot: &Transaction<'_>, now: i64) -> Result<i64> {
    let next: Option<i64> = snapshot
        .prepare_cached(
            "SELECT MIN(p.due) FROM prompts p WHERE p.active = 1 AND p.studyable = 1 AND p.due > ?1",
        )?
        .query_row([now], |r| r.get(0))?;
    Ok(next.unwrap_or(i64::MAX))
}

/// Every card `filter` lets through, in order. Cards with the same value
/// go by when they were added, that way round too.
fn order(snapshot: &Transaction<'_>, filter: &Filter, sort: CardSort) -> Result<Vec<Uuid>> {
    let way = if sort.reversed { "DESC" } else { "ASC" };
    // Materialised, or SQLite works each value out again for every place
    // the sort names it (measured on 35,000 questions: 110 ms).
    let sql = format!(
        "WITH v AS MATERIALIZED (
           SELECT k.id AS id, {key} AS value FROM cards k
           WHERE k.live = 1 AND {deck} IN (SELECT id FROM decks) {filter}
         ) SELECT id FROM v ORDER BY value IS NULL, value {way}, id {way}",
        key = sort.key.sql(),
        deck = filter.deck_column(),
        filter = filter.sql(),
    );
    let mut stmt = snapshot.prepare_cached(&sql)?;
    let values = filter.used_by(&stmt);
    Ok(stmt.query_map(params_from_iter(values), |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
}

/// What a question sorts by: its first line as a list shows it (a cloze's
/// answers blanked), from its first letter or digit on, case and accents
/// aside. `None` for one with nothing to read.
fn question_key(kind: CardKind, front: &str) -> Option<String> {
    let line =
        if kind == CardKind::Cloze { first_line(&blank_clozes(front, false)) } else { first_line(front) };
    let words = line.trim_start_matches(|c: char| !c.is_alphanumeric());
    let key = sort_key(if words.is_empty() { &line } else { words });
    (!key.is_empty()).then_some(key)
}

/// Adds `kata_question(kind, front)`, [`question_key`], to `conn`.
pub(super) fn register(conn: &Connection) -> rusqlite::Result<()> {
    let flags =
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC | FunctionFlags::SQLITE_INNOCUOUS;
    conn.create_scalar_function("kata_question", 2, flags, |ctx| {
        let (ValueRef::Text(kind), ValueRef::Text(front)) = (ctx.get_raw(0), ctx.get_raw(1)) else {
            return Ok(None);
        };
        // A kind this build doesn't know sorts by its text as it is.
        let kind = kind_from_text(&String::from_utf8_lossy(kind)).unwrap_or(CardKind::Basic);
        Ok(question_key(kind, &String::from_utf8_lossy(front)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_position_is_read_strictly() {
        assert_eq!(position("row:0").unwrap(), 0);
        assert_eq!(position("row:4294967295").unwrap(), 4_294_967_295);
        for bad in ["", "row:", "row:-1", "row:+1", "row:01", "row:4294967296", "0aff", "row:1 "] {
            assert!(matches!(position(bad), Err(CoreError::BadCursor)), "{bad:?}");
        }
    }

    #[test]
    fn a_question_starts_at_its_first_letter() {
        let key = |front| question_key(CardKind::Basic, front);
        assert_eq!(key("## **Été** 2"), Some("ete** 2".into()));
        assert_eq!(key("+"), Some("+".into()), "all marks: the marks themselves");
        assert_eq!(key(" \n "), None);
        assert_eq!(question_key(CardKind::Cloze, "{{c1::Paris}} is big"), Some("is big".into()));
    }
}
