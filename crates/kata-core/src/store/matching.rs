// SPDX-License-Identifier: AGPL-3.0-or-later
//! Matching cards on a condition: what AnkiConnect tools and `kata find`
//! search for, beyond Browse's words, state and deck. Each condition is SQL
//! over the card `k`, its values bound, never written into the text.

use std::fmt::Write as _;

use rusqlite::params_from_iter;
use rusqlite::types::Value;

use super::Library;
use super::fold::fold;
use super::search::{BrowseRow, FRONT_TO_SEARCH, StoredRow, front_of_k, row_columns};
use super::state::DUE_CARDS;
use crate::error::{CoreError, Result};
use crate::ids::{CardId, DeckId};

/// A field a condition looks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchField {
    Front,
    Back,
    Extra,
}

impl MatchField {
    const fn column(self) -> &'static str {
        match self {
            Self::Front => FRONT_TO_SEARCH,
            Self::Back => "k.back",
            Self::Extra => "k.extra",
        }
    }
}

/// Which cards to match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardMatch {
    /// Every condition holds; none at all matches every card.
    All(Vec<CardMatch>),
    Not(Box<CardMatch>),
    /// The text appears in a field, case and accents ignored.
    Text(String),
    /// The field's whole text is the pattern, case ignored; `*` stands for
    /// any run of characters.
    Field(MatchField, String),
    /// In one of these decks, or a deck inside one.
    Decks(Vec<DeckId>),
    /// A tag is the pattern (`*` for any run) or sits under one that is
    /// (`a::b` under `a`), case ignored.
    Tag(String),
    /// Numeric ids, as [`crate::ids::api_id`] works them out.
    ApiIds(Vec<i64>),
    New,
    Due,
    Suspended,
}

/// The condition as SQL, with its values from `?2` (`?1` is the time now).
struct Sql {
    values: Vec<Value>,
}

impl Sql {
    fn value(&mut self, value: Value) -> String {
        self.values.push(value);
        format!("?{}", self.values.len())
    }

    fn of(&mut self, condition: &CardMatch) -> String {
        match condition {
            CardMatch::All(all) if all.is_empty() => "1".into(),
            CardMatch::All(all) => {
                let parts: Vec<String> = all.iter().map(|c| self.of(c)).collect();
                format!("({})", parts.join(" AND "))
            }
            CardMatch::Not(inner) => format!("NOT ({})", self.of(inner)),
            CardMatch::Text(text) => {
                let word = self.value(Value::Text(fold(text)));
                format!("kata_has({word}, {FRONT_TO_SEARCH}, k.back, k.extra)")
            }
            CardMatch::Field(field, pattern) => {
                // Both sides in lower case: `LIKE` itself ignores A to Z only.
                let pattern = self.value(Value::Text(super::fold::lower_text(&like(pattern))));
                format!("kata_lower({}) LIKE {pattern} ESCAPE '\\'", field.column())
            }
            CardMatch::Decks(decks) if decks.is_empty() => "0".into(),
            CardMatch::Decks(decks) => {
                // One walk down from every deck named, seeded by one VALUES
                // list: SQLite caps a UNION at 500 arms, not VALUES' rows.
                let mut seeds = String::new();
                for (i, deck) in decks.iter().enumerate() {
                    let deck = self.value(Value::Blob(deck.as_uuid().as_bytes().to_vec()));
                    let _ = write!(seeds, "{}({deck})", if i > 0 { "," } else { "" });
                }
                format!("k.deck IN ({})", super::tree::subtree_of_sql(&seeds))
            }
            CardMatch::Tag(pattern) => {
                let exact = self.value(Value::Text(super::fold::lower_text(&like(pattern))));
                let under =
                    self.value(Value::Text(format!("{}::%", super::fold::lower_text(&like(pattern)))));
                format!(
                    "EXISTS (SELECT 1 FROM json_each(k.tags) t WHERE kata_lower(t.value) LIKE {exact} ESCAPE '\\' OR kata_lower(t.value) LIKE {under} ESCAPE '\\')"
                )
            }
            CardMatch::ApiIds(ids) => {
                let ids = self.value(Value::Text(serde_json::to_string(ids).unwrap_or_else(|_| "[]".into())));
                format!("k.api_id IN (SELECT value FROM json_each({ids}))")
            }
            CardMatch::New => "k.progress = 'new'".into(),
            CardMatch::Due => format!("k.id IN ({DUE_CARDS})"),
            CardMatch::Suspended => "k.suspended = 1".into(),
        }
    }
}

/// The live cards whose ids lie from `?1` to `?2`, by id, at most `?3`.
const ID_START_SQL: &str =
    "SELECT id FROM cards WHERE id >= ?1 AND id <= ?2 AND live = 1 ORDER BY id LIMIT ?3";

/// `pattern` for SQL's `LIKE`: `*` any run, `%`, `_` and `\` only text.
fn like(pattern: &str) -> String {
    let mut out = String::with_capacity(pattern.len());
    for c in pattern.chars() {
        match c {
            '*' => out.push('%'),
            '%' | '_' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out
}

impl Library {
    /// The live cards `condition` matches, drafts included, in the order
    /// they were added, each with its numeric id.
    ///
    /// # Errors
    /// SQLite's own.
    pub fn match_cards(&self, condition: &CardMatch) -> Result<Vec<(CardId, i64)>> {
        let mut sql = Sql { values: vec![Value::Integer(self.now_ms())] };
        let condition = sql.of(condition);
        let mut stmt = self.conn.prepare(&format!(
            "SELECT k.id, k.api_id FROM cards k WHERE k.live = 1 AND {condition} ORDER BY k.rowid"
        ))?;
        // Placeholders are numbered, so the statement takes the first
        // values; with none but the time now unused, it takes none.
        let used = stmt.parameter_count().min(sql.values.len());
        let rows = stmt.query_map(params_from_iter(&sql.values[..used]), |row| {
            Ok((row.get::<_, uuid::Uuid>(0)?, row.get::<_, i64>(1)?))
        })?;
        let mut found = Vec::new();
        for row in rows {
            let (id, api) = row?;
            found.push((CardId::from_uuid(id), api));
        }
        Ok(found)
    }

    /// The cards as Browse lists them, in the order given, but with clozes
    /// as typed: other apps edit what they read. Cards not live are left out.
    ///
    /// # Errors
    /// SQLite's own.
    pub fn rows(&self, ids: &[CardId]) -> Result<Vec<BrowseRow>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT k.id, k.deck, k.kind, {front}, x'', {columns}
             FROM cards k WHERE k.id = ?2 AND k.live = 1",
            front = front_of_k(),
            columns = row_columns(),
        ))?;
        let now = self.now_ms();
        let mut rows = Vec::with_capacity(ids.len());
        for id in ids {
            let found = stmt.query_map(rusqlite::params![now, id.as_uuid()], StoredRow::read)?;
            for row in found {
                rows.push(row?.decode()?.0);
            }
        }
        Ok(rows)
    }

    /// The live cards whose id starts with `prefix` (hex digits in either
    /// case, dashes ignored), at most `most` of them, by id.
    ///
    /// # Errors
    /// `InvalidInput` for a prefix that isn't hex digits.
    pub fn cards_starting(&self, prefix: &str, most: u32) -> Result<Vec<CardId>> {
        let digits: Vec<u8> = prefix
            .chars()
            .filter(|&c| c != '-')
            .map(|c| c.to_digit(16).and_then(|d| u8::try_from(d).ok()))
            .collect::<Option<_>>()
            .filter(|d: &Vec<u8>| !d.is_empty() && d.len() <= 32)
            .ok_or_else(|| CoreError::InvalidInput(format!("`{prefix}` isn't the start of an id.")))?;
        // The ids it starts are a range of the key: from the start with
        // every digit after it 0, to the start with every digit after it f.
        let (mut low, mut high) = ([0_u8; 16], [0xff_u8; 16]);
        for (i, &d) in digits.iter().enumerate() {
            let shift = if i % 2 == 0 { 4 } else { 0 };
            low[i / 2] = (low[i / 2] & !(0x0f << shift)) | (d << shift);
            high[i / 2] = (high[i / 2] & !(0x0f << shift)) | (d << shift);
        }
        let mut stmt = self.conn.prepare_cached(ID_START_SQL)?;
        let ids = stmt
            .query_map(rusqlite::params![low.to_vec(), high.to_vec(), most], |r| r.get::<_, uuid::Uuid>(0))?;
        Ok(ids.map(|id| id.map(CardId::from_uuid)).collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    use crate::clock::ManualClock;
    use crate::store::Library;

    /// Each id start is a range of the cards' primary key, not a walk
    /// through every card: a request may name thousands of them.
    #[test]
    fn an_id_start_searches_the_id_index() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(&dir.path().join("l.kata"), Box::new(ManualClock::new(0))).unwrap();
        let plan: Vec<String> = lib
            .conn
            .prepare(&format!("EXPLAIN QUERY PLAN {}", super::ID_START_SQL))
            .unwrap()
            .query_map(rusqlite::params![vec![0_u8; 16], vec![0xff_u8; 16], 10], |r| r.get::<_, String>(3))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert!(plan.iter().any(|step| step.starts_with("SEARCH cards")), "{plan:?}");
        assert!(!plan.iter().any(|step| step.starts_with("SCAN cards")), "{plan:?}");
    }
}
