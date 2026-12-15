// SPDX-License-Identifier: AGPL-3.0-or-later
//! Matching cards on a condition: what AnkiConnect tools and `kata find`
//! search for, beyond Browse's words, state and deck. Each condition is SQL
//! over the card `k`, its values bound, never written into the text.

use std::fmt::Write as _;

use rusqlite::params_from_iter;
use rusqlite::types::Value;

use super::Library;
use super::fold::fold;
use super::state::DUE_CARDS;
use crate::error::Result;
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
            Self::Front => "k.front",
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
                format!("kata_has({word}, k.front, k.back, k.extra)")
            }
            CardMatch::Field(field, pattern) => {
                let pattern = self.value(Value::Text(like(pattern)));
                format!("{} LIKE {pattern} ESCAPE '\\'", field.column())
            }
            CardMatch::Decks(decks) if decks.is_empty() => "0".into(),
            CardMatch::Decks(decks) => {
                let mut sql = String::from("k.deck IN (");
                for (i, deck) in decks.iter().enumerate() {
                    let deck = self.value(Value::Blob(deck.as_uuid().as_bytes().to_vec()));
                    if i > 0 {
                        sql.push_str(" UNION ");
                    }
                    let _ = write!(sql, "SELECT id FROM ({})", super::tree::subtree_sql(&deck));
                }
                sql.push(')');
                sql
            }
            CardMatch::Tag(pattern) => {
                let exact = self.value(Value::Text(like(pattern)));
                let under = self.value(Value::Text(format!("{}::%", like(pattern))));
                format!(
                    "EXISTS (SELECT 1 FROM json_each(k.tags) t WHERE t.value LIKE {exact} ESCAPE '\\' OR t.value LIKE {under} ESCAPE '\\')"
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
}
