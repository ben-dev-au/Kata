// SPDX-License-Identifier: AGPL-3.0-or-later
//! Searching every card's text, and paging through cards in deck order.

use std::borrow::Cow;
use std::collections::HashSet;
use std::fmt::Write as _;

use kata_render::{blank_clozes, without_boxes};
use rusqlite::types::Value;
use rusqlite::{OptionalExtension as _, Row, Statement, Transaction, params_from_iter};
use serde::Serialize;
use uuid::Uuid;

use super::Library;
use super::codec::{from_optional_json, kind_from_text, kind_text};
use super::fold::{fold, lower_text};
use super::order::{CardSort, DUE_OF_K, KNOWN_OF_K};
use super::state::{CardState, DUE_CARDS, STATE_OF_K};
use crate::error::{CoreError, Result};
use crate::event::DraftNote;
use crate::ids::{CardId, DeckId};
use crate::model::CardKind;

/// The most rows one page may hold.
pub const MAX_PAGE: u32 = 500;

/// The longest search text, in characters.
pub const MAX_SEARCH_CHARS: usize = 200;

/// The index finds words of this many characters or more (it is built of
/// three-character pieces); shorter words are scanned for.
const INDEXED_CHARS: usize = 3;

/// The most words a search sends to the index, longest first; the rest are
/// checked like short words, on the cards the index lets through. Each word
/// the index takes costs about 2 ms a first page on 35,000 cards: a pasted
/// 200-character paragraph took 47 ms with every word, 31 ms with 8, and
/// 21 ms with 4.
const INDEXED_WORDS: usize = 4;

/// What a box's name is written with a backslash before.
const MARKS: [char; 4] = [':', '\\', '{', '}'];

/// A row shows this many characters of the front at most.
const ROW_CHARS: usize = 200;

/// How much of the front a row reads to find its first line.
const ROW_READ_CHARS: u32 = 2_000;

/// The start of card `k`'s front, as a row reads it: one character past
/// [`ROW_READ_CHARS`], which tells a front cut there from one that ends there.
pub(super) fn front_of_k() -> String {
    format!("substr(k.front, 1, {})", ROW_READ_CHARS + 1)
}

/// Card `k`'s front as a search reads it: a picture card's question and the
/// names of its boxes, never how a box is written.
pub(super) const FRONT_TO_SEARCH: &str =
    "CASE k.kind WHEN 'picture' THEN kata_picture_words(k.front) ELSE k.front END";

/// A card is often forgotten once a prompt of it has been learnt and then
/// got wrong this many times.
pub const OFTEN_FORGOTTEN: u32 = 4;

/// What to list: cards holding every word of `text` (case and accents
/// ignored), in `deck` or a deck inside it (in `deck` alone when `own`),
/// that every filter lets through. Empty text and a filter of `None` let
/// all through; a filter with nothing chosen lets none.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct BrowseQuery {
    pub text: String,
    pub deck: Option<DeckId>,
    /// Only the deck's own cards, none from the decks inside it.
    pub own: bool,
    /// Only cards in one of these states.
    pub states: Option<Vec<CardState>>,
    /// Only cards in one of these decks themselves, not in decks inside them.
    pub decks: Option<Vec<DeckId>>,
    pub kinds: Option<Vec<CardKind>>,
    /// Only cards with one of these tags, or one under it (`a::b` under
    /// `a`), case ignored.
    pub tags: Option<Vec<String>>,
    /// Only cards often forgotten: see [`OFTEN_FORGOTTEN`].
    pub forgotten: bool,
    /// Only suspended cards, or none of them; `None` lists both.
    pub suspended: Option<bool>,
    /// The order; `None` for tree order, each deck's oldest card first.
    pub sort: Option<CardSort>,
    /// Only drafts and cards with a suggested change; otherwise drafts are
    /// left out.
    pub drafts: bool,
}

/// One card in a list.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct BrowseRow {
    pub id: CardId,
    pub deck: DeckId,
    pub kind: CardKind,
    /// The first non-empty line of the front, as typed (Markdown marks and
    /// all), cut to 200 characters. [`Library::browse`] blanks a cloze
    /// card's answers (`[…]`); [`Library::rows`] doesn't. Shown as text,
    /// never as HTML.
    pub front: String,
    pub state: CardState,
    /// Who wrote it, while it is a draft.
    pub draft: Option<DraftNote>,
    /// When it is next asked (ms); `None` when never studied or suspended.
    pub due: Option<i64>,
    /// When it was last answered (ms).
    pub studied: Option<i64>,
    /// When it was added (ms).
    pub added: i64,
    /// Whole days it is likely to be remembered, by its weakest prompt;
    /// `None` when never studied.
    pub known: Option<u32>,
    pub suspended: bool,
}

/// A page of a list, and where the next one starts.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct BrowsePage {
    /// How many cards the query matches, on the first page only: counting
    /// costs more than a page, and scrolling must stay quick. `None` on the
    /// pages after.
    pub total: Option<u32>,
    pub rows: Vec<BrowseRow>,
    /// Pass back to get the page after this one; `None` on the last.
    pub next: Option<String>,
}

/// Where a page ends: the last row's place in the order (its deck's place
/// in tree order, the deck, the card). Cards are ordered by id within a deck,
/// and ids grow with time, so a card added during a scroll lands after the
/// cards of its deck already there.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Cursor {
    path: Vec<u8>,
    deck: Uuid,
    card: Uuid,
}

impl Cursor {
    /// Hex of the deck, the card, then the deck's tree-order key: opaque to callers,
    /// and decoded strictly.
    fn encode(&self) -> String {
        to_hex(self.deck.as_bytes().iter().chain(self.card.as_bytes()).chain(self.path.iter()).copied())
    }

    fn decode(text: &str) -> Result<Self> {
        let bytes = from_hex(text).ok_or(CoreError::BadCursor)?;
        if bytes.len() < 32 {
            return Err(CoreError::BadCursor);
        }
        let (ids, path) = bytes.split_at(32);
        let uuid = |b: &[u8]| Uuid::from_slice(b).map_err(|_| CoreError::BadCursor);
        if !super::tree::looks_like_key(path) {
            return Err(CoreError::BadCursor);
        }
        Ok(Self { deck: uuid(&ids[..16])?, card: uuid(&ids[16..])?, path: path.to_vec() })
    }
}

/// Lower-case hex of `bytes`, two digits a byte.
pub(super) fn to_hex(bytes: impl IntoIterator<Item = u8>) -> String {
    let mut out = String::new();
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// Lower-case hex to bytes, or `None` for anything else.
pub(super) fn from_hex(text: &str) -> Option<Vec<u8>> {
    let digit = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    };
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    let (pairs, _) = bytes.as_chunks::<2>();
    pairs.iter().map(|[high, low]| Some(digit(*high)? << 4 | digit(*low)?)).collect()
}

/// SQL conditions over the card `k`, with their values numbered from `?1`.
/// The time now is always `?1`, as the state expression expects.
#[derive(Clone)]
pub(super) struct Filter {
    sql: String,
    values: Vec<Value>,
    /// Whether only due cards match, so a count is best led by the due
    /// prompts rather than by the cards.
    due_only: bool,
}

impl Filter {
    pub(super) fn new(query: &BrowseQuery, now_ms: i64) -> Self {
        let mut filter = Self { sql: String::new(), values: vec![Value::Integer(now_ms)], due_only: false };
        if let Some(deck) = query.deck {
            let deck = filter.value(Value::Blob(deck.as_uuid().as_bytes().to_vec()));
            if query.own {
                let _ = write!(filter.sql, " AND k.deck = {deck}");
            } else {
                let _ = write!(filter.sql, " AND k.deck IN ({})", super::tree::subtree_sql(&deck));
            }
        }
        filter.sql.push_str(if query.drafts {
            " AND (k.draft IS NOT NULL OR k.suggestion IS NOT NULL)"
        } else {
            " AND k.draft IS NULL"
        });
        filter.text(&query.text);
        if let Some(states) = &query.states {
            filter.states(states);
        }
        if let Some(decks) = &query.decks {
            let decks = decks.iter().map(|d| Value::Blob(d.as_uuid().as_bytes().to_vec()));
            filter.any_of("k.deck", decks);
        }
        if let Some(kinds) = &query.kinds {
            filter.any_of("k.kind", kinds.iter().map(|k| Value::Text(kind_text(*k).into())));
        }
        if let Some(tags) = &query.tags {
            filter.tags(tags);
        }
        if query.forgotten {
            let _ = write!(
                filter.sql,
                " AND k.id IN (SELECT p.card FROM prompts p WHERE p.active = 1 AND p.lapses >= {OFTEN_FORGOTTEN})"
            );
        }
        if let Some(only) = query.suspended {
            let _ = write!(filter.sql, " AND k.suspended = {}", i32::from(only));
        }
        filter
    }

    /// The conditions, each starting ` AND `.
    pub(super) fn sql(&self) -> &str {
        &self.sql
    }

    /// The card's deck, to check it is one known. Led by the due prompts,
    /// the deck check must not lead too: SQLite would otherwise try every
    /// deck with every due card (measured: 32 ms against 4 ms on 35,000
    /// cards). The `+` keeps it off the index.
    pub(super) const fn deck_column(&self) -> &'static str {
        if self.due_only { "+k.deck" } else { "k.deck" }
    }

    /// The values `stmt` takes: placeholders are numbered from `?1`, so
    /// those it uses are always the first ones (the time now may go
    /// unused).
    pub(super) fn used_by<'a>(&'a self, stmt: &Statement<'_>) -> &'a [Value] {
        &self.values[..stmt.parameter_count().min(self.values.len())]
    }

    /// Add `value`, returning its placeholder.
    fn value(&mut self, value: Value) -> String {
        self.values.push(value);
        format!("?{}", self.values.len())
    }

    /// Every word must match, with case and accents ignored. Up to
    /// [`INDEXED_WORDS`] of the longest words the index can find go to it,
    /// each as a quoted phrase, so FTS5's own syntax (`AND`, `*`, `NEAR`,
    /// quotes) is only ever text. The others are looked for in each field
    /// by `kata_has`, which folds as the index does, after the index has
    /// narrowed the cards. A word's length is counted as the index counts
    /// it, accents removed: `e\u{301}e` is two characters, too short for it.
    ///
    /// The index holds a box's name as written, and any of [`MARKS`] in one
    /// may have a backslash before it. So of a word with marks the index is
    /// asked only for the pieces between them, and the word itself is looked
    /// for as the others are.
    fn text(&mut self, text: &str) {
        let mut seen = HashSet::new();
        // What the index may be asked for: each word or piece, folded, and
        // whether it is a whole word.
        let mut parts: Vec<(&str, String, bool)> = Vec::new();
        let mut scanned: Vec<String> = Vec::new();
        for word in text.split_whitespace().filter(|word| seen.insert(*word)) {
            if word.contains(MARKS) {
                scanned.push(fold(word));
                parts.extend(word.split(MARKS).map(|piece| (piece, fold(piece), false)));
            } else {
                parts.push((word, fold(word), true));
            }
        }
        // Longest first: a long word is likely the rarest. The sort is
        // stable, so words of one length keep the order typed.
        parts.sort_by_cached_key(|(_, folded, _)| std::cmp::Reverse(folded.chars().count()));
        let indexed = parts
            .iter()
            .take(INDEXED_WORDS)
            .take_while(|(_, folded, _)| folded.chars().count() >= INDEXED_CHARS)
            .count();
        let rest = parts.split_off(indexed);
        scanned.extend(rest.into_iter().filter(|(.., whole)| *whole).map(|(_, folded, _)| folded));
        if !parts.is_empty() {
            let phrases: Vec<String> = parts.iter().map(|(part, ..)| phrase(part)).collect();
            let phrases = self.value(Value::Text(phrases.join(" AND ")));
            let _ = write!(
                self.sql,
                " AND k.rowid IN (SELECT rowid FROM card_text WHERE card_text MATCH {phrases})"
            );
        }
        for folded in scanned {
            let word = self.value(Value::Text(folded));
            let _ = write!(self.sql, " AND kata_has({word}, {FRONT_TO_SEARCH}, k.back, k.extra)");
        }
        // The index holds a picture card's boxes as written, so each word it
        // found there is looked for again in what the card says.
        let found: Vec<String> =
            parts.into_iter().filter(|(.., whole)| *whole).map(|(_, folded, _)| folded).collect();
        if !found.is_empty() {
            self.sql.push_str(" AND (k.kind IS NOT 'picture'");
            for (i, folded) in found.into_iter().enumerate() {
                let word = self.value(Value::Text(folded));
                let join = if i == 0 { " OR (" } else { " AND " };
                let _ =
                    write!(self.sql, "{join}kata_has({word}, kata_picture_words(k.front), k.back, k.extra)");
            }
            self.sql.push_str("))");
        }
    }

    /// Only cards where `column` is one of `values`; none for no values.
    fn any_of(&mut self, column: &str, values: impl Iterator<Item = Value>) {
        let values: Vec<String> = values.map(|value| self.value(value)).collect();
        let _ = write!(self.sql, " AND {column} IN ({})", values.join(","));
    }

    /// A due card is due whatever its progress, so the others are asked for
    /// by their progress with the due ones taken out.
    fn states(&mut self, states: &[CardState]) {
        let due = states.contains(&CardState::Due);
        let progress: Vec<&str> =
            [(CardState::New, "new"), (CardState::Learning, "learning"), (CardState::Mastered, "mastered")]
                .into_iter()
                .filter(|(state, _)| states.contains(state))
                .map(|(_, name)| name)
                .collect();
        if due && progress.len() == 3 {
            return;
        }
        if due && progress.is_empty() {
            self.due_only = true;
            let _ = write!(self.sql, " AND k.id IN ({DUE_CARDS})");
            return;
        }
        let names: Vec<String> =
            progress.iter().map(|name| self.value(Value::Text((*name).into()))).collect();
        let names = names.join(",");
        let _ = if due {
            write!(self.sql, " AND (k.progress IN ({names}) OR k.id IN ({DUE_CARDS}))")
        } else {
            write!(self.sql, " AND k.progress IN ({names}) AND k.id NOT IN ({DUE_CARDS})")
        };
    }

    /// Only cards with one of `tags`, or a tag under one. A tag is compared
    /// whole, so `%`, `_` and `*` are only text.
    fn tags(&mut self, tags: &[String]) {
        let any: Vec<String> = tags
            .iter()
            .map(|tag| {
                let tag = lower_text(tag);
                let under = self.value(Value::Text(format!("{tag}::")));
                let tag = self.value(Value::Text(tag));
                format!("t.tag = {tag} OR substr(t.tag, 1, length({under})) = {under}")
            })
            .collect();
        let any = if any.is_empty() { "0".into() } else { any.join(" OR ") };
        let _ = write!(
            self.sql,
            " AND k.tags != '[]' AND EXISTS (
               SELECT 1 FROM (SELECT kata_lower(value) AS tag FROM json_each(k.tags)) t WHERE {any})"
        );
    }
}

/// The first non-empty line of `front`, cut to [`ROW_CHARS`] characters.
pub(super) fn first_line(front: &str) -> String {
    let line = front.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
    line.chars().take(ROW_CHARS).collect()
}

impl Library {
    /// A page of the cards `query` matches, in tree order (each deck's place
    /// in the deck list, then deck, then card id), starting after `after` (a page's
    /// `next`), `limit` rows at most. Suspended cards are listed; deleted
    /// ones are not.
    ///
    /// # Errors
    /// `BadCursor` for an `after` no page gave; `InvalidInput` for a limit
    /// of 0 or over [`MAX_PAGE`], or text over [`MAX_SEARCH_CHARS`].
    pub fn browse(&self, query: &BrowseQuery, after: Option<&str>, limit: u32) -> Result<BrowsePage> {
        self.page(query, Start::After(after), limit)
    }

    /// The page starting at row `index` of the same list (0 is the top),
    /// with the count. It skips the rows before, so it costs about as much
    /// as counting them: it serves a jump, or reading a list again after the
    /// library changed (when earlier pages' `next` may point elsewhere).
    /// Scrolling on uses [`Library::browse`] with the page's `next`.
    ///
    /// # Errors
    /// `InvalidInput` as for [`Library::browse`].
    pub fn browse_at(&self, query: &BrowseQuery, index: u32, limit: u32) -> Result<BrowsePage> {
        self.page(query, Start::At(index), limit)
    }

    fn page(&self, query: &BrowseQuery, start: Start<'_>, limit: u32) -> Result<BrowsePage> {
        if limit == 0 || limit > MAX_PAGE {
            return Err(CoreError::InvalidInput(format!("a page holds 1 to {MAX_PAGE} rows")));
        }
        if query.text.chars().count() > MAX_SEARCH_CHARS {
            return Err(CoreError::InvalidInput(format!(
                "search text is {MAX_SEARCH_CHARS} characters at most"
            )));
        }
        if let Some(sort) = query.sort {
            return self.sorted_page(query, sort, start, limit);
        }
        let filter = Filter::new(query, self.wall.now_ms());
        let snapshot = self.read_snapshot()?;
        let (after, total) = match start {
            Start::After(None) | Start::At(0) => (None, Some(count(&snapshot, &filter)?)),
            Start::After(Some(text)) => (Some(Cursor::decode(text)?), None),
            Start::At(index) => {
                let total = Some(count(&snapshot, &filter)?);
                match key_of_row(&snapshot, &filter, index - 1)? {
                    Some(cursor) => (Some(cursor), total),
                    None => return Ok(BrowsePage { total, rows: Vec::new(), next: None }),
                }
            }
        };
        let fetch = limit + 1;
        let mut rows = Vec::new();
        if let Some(cursor) = &after {
            rows = rest_of_deck(&snapshot, &filter, cursor, fetch)?;
        }
        let left = fetch - u32::try_from(rows.len()).unwrap_or(fetch);
        if left > 0 {
            rows.extend(later_decks(&snapshot, &filter, after.as_ref(), left)?);
        }
        let next = if rows.len() > limit as usize {
            rows.truncate(limit as usize);
            rows.last().map(|(row, path)| {
                Cursor { path: path.clone(), deck: row.deck.as_uuid(), card: row.id.as_uuid() }.encode()
            })
        } else {
            None
        };
        Ok(BrowsePage { total, rows: rows.into_iter().map(|(row, _)| row).collect(), next })
    }
}

/// Where a page starts: after a cursor (or at the top), or at a row number.
#[derive(Clone, Copy)]
pub(super) enum Start<'a> {
    After(Option<&'a str>),
    At(u32),
}

/// How many live cards `filter` matches, in decks that are known.
fn count(snapshot: &Transaction<'_>, filter: &Filter) -> Result<u32> {
    let deck = filter.deck_column();
    let sql = format!(
        "SELECT COUNT(*) FROM cards k WHERE k.live = 1 AND {deck} IN (SELECT id FROM decks) {}",
        filter.sql
    );
    let mut stmt = snapshot.prepare_cached(&sql)?;
    let values = filter.used_by(&stmt);
    Ok(stmt.query_row(params_from_iter(values), |r| r.get(0))?)
}

/// The cards after the cursor's card in the cursor's deck, by the deck's
/// index (so a page late in a big deck seeks rather than scans).
fn rest_of_deck(
    snapshot: &Transaction<'_>,
    filter: &Filter,
    cursor: &Cursor,
    fetch: u32,
) -> Result<Vec<(BrowseRow, Vec<u8>)>> {
    let mut filter = filter.clone();
    let name = filter.value(Value::Blob(cursor.path.clone()));
    let deck = filter.value(Value::Blob(cursor.deck.as_bytes().to_vec()));
    let card = filter.value(Value::Blob(cursor.card.as_bytes().to_vec()));
    let fetch = filter.value(Value::Integer(fetch.into()));
    let sql = format!(
        "SELECT k.id, k.deck, k.kind, {front}, {name}, {columns}
         FROM cards k INDEXED BY cards_by_deck
         WHERE k.live = 1 AND k.deck = {deck} AND k.id > {card} {filter}
         ORDER BY k.id LIMIT {fetch}",
        front = front_of_k(),
        columns = row_columns(),
        filter = filter.sql,
    );
    page_rows(snapshot, &filter, &sql)
}

/// The cards of the decks after the cursor's deck (or of every deck), in
/// order: the deck's place in tree order, deck, card.
fn later_decks(
    snapshot: &Transaction<'_>,
    filter: &Filter,
    cursor: Option<&Cursor>,
    fetch: u32,
) -> Result<Vec<(BrowseRow, Vec<u8>)>> {
    let mut filter = filter.clone();
    let after = match cursor {
        None => String::new(),
        Some(c) => {
            let name = filter.value(Value::Blob(c.path.clone()));
            let deck = filter.value(Value::Blob(c.deck.as_bytes().to_vec()));
            format!("WHERE (path_key, id) > ({name}, {deck})")
        }
    };
    let fetch = filter.value(Value::Integer(fetch.into()));
    // The decks in order, then each deck's cards: `CROSS JOIN` keeps SQLite
    // to that order, so it sorts within a deck and stops at the page's end,
    // rather than sorting every card (measured: 0.2 ms against 6 ms for a
    // first page of 35,000 cards). Within a deck it still sorts every card
    // that matches, so only the keys are sorted, and the state and text are
    // read for the page's rows alone (measured: 13 ms against 28 ms for one
    // deck of 35,000 cards).
    let sql = format!(
        "WITH dk AS MATERIALIZED (
           SELECT id, path_key AS fname FROM decks {after} ORDER BY 2, 1
         ),
         page AS MATERIALIZED (
           SELECT k.id AS card, dk.id AS deck, dk.fname AS fname
           FROM dk CROSS JOIN cards k ON k.deck = dk.id
           WHERE k.live = 1 {filter}
           ORDER BY dk.fname, dk.id, k.id LIMIT {fetch}
         )
         SELECT k.id, k.deck, k.kind, {front}, page.fname, {columns}
         FROM page CROSS JOIN cards k ON k.id = page.card
         ORDER BY page.fname, page.deck, page.card",
        front = front_of_k(),
        columns = row_columns(),
        filter = filter.sql,
    );
    page_rows(snapshot, &filter, &sql)
}

/// The place in the order of row `index` (0 is the top), or `None` past the
/// end. It reads only the keys of the rows it skips, not their text or
/// state (measured on 35,000 cards: the last row in 31 ms reading whole
/// rows).
fn key_of_row(snapshot: &Transaction<'_>, filter: &Filter, index: u32) -> Result<Option<Cursor>> {
    let mut filter = filter.clone();
    let index = filter.value(Value::Integer(index.into()));
    // Due cards are few: start from them and sort, rather than walk every
    // card in order and test each.
    let join = if filter.due_only {
        "cards k JOIN dk ON dk.id = +k.deck"
    } else {
        "dk CROSS JOIN cards k ON k.deck = dk.id"
    };
    let sql = format!(
        "WITH dk AS MATERIALIZED (
           SELECT id, path_key AS fname FROM decks ORDER BY 2, 1
         )
         SELECT dk.fname, dk.id, k.id
         FROM {join}
         WHERE k.live = 1 {filter}
         ORDER BY dk.fname, dk.id, k.id LIMIT 1 OFFSET {index}",
        filter = filter.sql,
    );
    let mut stmt = snapshot.prepare_cached(&sql)?;
    let values = filter.used_by(&stmt);
    let key = stmt
        .query_row(params_from_iter(values), |r| {
            Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, Uuid>(1)?, r.get::<_, Uuid>(2)?))
        })
        .optional()?;
    Ok(key.map(|(path, deck, card)| Cursor { path, deck, card }))
}

fn page_rows(snapshot: &Transaction<'_>, filter: &Filter, sql: &str) -> Result<Vec<(BrowseRow, Vec<u8>)>> {
    let mut stmt = snapshot.prepare_cached(sql)?;
    let values = filter.used_by(&stmt);
    stmt.query_map(params_from_iter(values), StoredRow::read)?
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .map(|row| row.without_answers()?.decode())
        .collect()
}

/// What a row reads of the card `k` after its id, deck, kind, front and
/// the deck's tree-order key, as [`StoredRow::read`] takes them.
pub(super) fn row_columns() -> String {
    format!("{STATE_OF_K}, k.draft, {DUE_OF_K}, k.studied, k.added, {KNOWN_OF_K}, k.suspended")
}

/// A row as the page query returns it.
pub(super) struct StoredRow {
    id: Uuid,
    deck: Uuid,
    kind: String,
    front: String,
    state: String,
    /// The deck's tree-order key, for the cursor.
    deck_path: Vec<u8>,
    draft: Option<String>,
    due: Option<i64>,
    studied: Option<i64>,
    added: i64,
    known: Option<f64>,
    suspended: bool,
}

impl StoredRow {
    pub(super) fn read(r: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: r.get(0)?,
            deck: r.get(1)?,
            kind: r.get(2)?,
            front: r.get(3)?,
            deck_path: r.get(4)?,
            state: r.get(5)?,
            draft: r.get(6)?,
            due: r.get(7)?,
            studied: r.get(8)?,
            added: r.get(9)?,
            known: r.get(10)?,
            suspended: r.get(11)?,
        })
    }

    /// The row without its answers, before its first line
    /// is taken: a cloze may run over lines, or past what was read.
    pub(super) fn without_answers(mut self) -> Result<Self> {
        self.front = without_answers(kind_from_text(&self.kind)?, &self.front).into_owned();
        Ok(self)
    }

    /// The row, and the deck's tree-order key.
    pub(super) fn decode(self) -> Result<(BrowseRow, Vec<u8>)> {
        let state = CardState::from_text(&self.state)
            .ok_or_else(|| CoreError::InvalidInput(format!("unknown card state {:?}", self.state)))?;
        let row = BrowseRow {
            id: CardId::from_uuid(self.id),
            deck: DeckId::from_uuid(self.deck),
            kind: kind_from_text(&self.kind)?,
            front: first_line(&self.front),
            state,
            draft: from_optional_json(self.draft.as_deref())?,
            due: self.due,
            studied: self.studied,
            added: self.added,
            known: self.known.map(whole_days),
            suspended: self.suspended,
        };
        Ok((row, self.deck_path))
    }
}

/// The start of a front, as [`front_of_k`] reads it, without its answers:
/// a cloze's blanked, a picture's boxes left out, one whose end is past what
/// was read among them.
pub(super) fn without_answers(kind: CardKind, front: &str) -> Cow<'_, str> {
    let cut = || front.chars().nth(ROW_READ_CHARS as usize).is_some();
    match kind {
        CardKind::Cloze => blank_clozes(front, cut()),
        CardKind::Picture => without_boxes(front, cut()),
        _ => Cow::Borrowed(front),
    }
}

/// `word` as the index is asked for it: only ever text.
fn phrase(word: &str) -> String {
    format!("\"{}\"", word.replace('"', "\"\""))
}

/// `days` rounded down, so a card short of mastered never reads as there.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped to the range first")]
fn whole_days(days: f64) -> u32 {
    days.clamp(0.0, f64::from(u32::MAX)) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cursor_reads_back() {
        let cursor = Cursor {
            path: [&[0x77, 0x01][..], &[0; 17]].concat(),
            deck: Uuid::from_u128(1),
            card: Uuid::from_u128(u128::MAX),
        };
        assert_eq!(Cursor::decode(&cursor.encode()).unwrap(), cursor);
    }

    #[test]
    fn hex_is_strict() {
        assert_eq!(from_hex("0aff"), Some(vec![10, 255]));
        for bad in ["0", "0A", "zz", "0g", " 0"] {
            assert_eq!(from_hex(bad), None, "{bad}");
        }
    }
}
