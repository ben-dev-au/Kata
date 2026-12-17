// SPDX-License-Identifier: AGPL-3.0-or-later
//! Drafts and suggested changes: cards an assistant wrote, and changes it
//! proposed to cards already here, each waiting for the user to keep or
//! discard it. A draft is never studied or counted until kept; a card with a
//! suggestion is studied as it is.

use std::collections::{HashMap, HashSet};

use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::codec::{card_field_value, from_optional_json, kind_from_text, kind_text, list_from_json};
use super::{CardDetail, Library, Table};
use crate::error::{CoreError, Result};
use crate::event::{CardField, DRAFT_BY_CHARS, DraftNote, EntityRef, MAX_FIELD_BYTES, Op, Suggestion};
use crate::ids::{ApiTable, CardId, DeckId};
use crate::model::{CardKind, NewCard};

/// What keeping or discarding did.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeepCounts {
    pub drafts: u32,
    pub suggestions: u32,
    /// Cards deleted meanwhile, left alone.
    pub gone: u32,
    /// Cards left waiting because what waits changed since the person saw
    /// it; never for an assistant's own Keep, which names no version.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub changed: u32,
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde passes a reference
fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// How many drafts and suggested changes are waiting.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftCounts {
    pub drafts: u32,
    pub suggestions: u32,
}

/// A live card's draft and suggestion columns, as stored.
type Waiting = (Option<String>, Option<String>);

fn check(note: &DraftNote) -> Result<()> {
    if note.fits() {
        Ok(())
    } else {
        Err(CoreError::InvalidInput(
            "a draft's tool name is at most 120 characters, its source 300 and its passage 4,000".into(),
        ))
    }
}

impl Library {
    /// Adds cards, each with its multiple-choice options, in one commit;
    /// as drafts when `draft` says who wrote them.
    ///
    /// # Errors
    /// `NotFound` if the deck isn't live; `InvalidInput` for a note past its
    /// lengths; `FieldTooLarge` past 256 KB.
    pub fn add_cards_as(
        &mut self,
        deck: DeckId,
        cards: Vec<(NewCard, Vec<String>)>,
        draft: Option<&DraftNote>,
    ) -> Result<Vec<CardId>> {
        if let Some(note) = draft {
            check(note)?;
        }
        self.require_live(Table::Decks, deck.as_uuid(), "deck")?;
        let mut ids = Vec::with_capacity(cards.len());
        let ops = cards
            .into_iter()
            .map(|(card, choices)| {
                let id = CardId::new();
                ids.push(id);
                let mut fields = vec![
                    CardField::Deck(deck),
                    CardField::Kind(card.kind),
                    CardField::Front(card.front),
                    CardField::Back(card.back),
                    CardField::Extra(card.extra),
                    CardField::Tags(card.tags),
                    CardField::Suspended(false),
                    CardField::Choices(choices),
                ];
                if let Some(note) = draft {
                    fields.push(CardField::Draft(Some(note.clone())));
                }
                Op::SetCard { id, fields }
            })
            .collect();
        self.commit(ops)?;
        Ok(ids)
    }

    /// Holds `suggestion` beside the card until it is kept or discarded.
    /// Fields it names replace those of a suggestion already there; the
    /// rest of that one stands. A card that is itself a draft takes the
    /// change at once and stays a draft, so what the person reviews is what
    /// Keep keeps. Returns true when the card was a draft, as the same
    /// write found it.
    ///
    /// # Errors
    /// `NotFound` if the card isn't live; `InvalidInput` for a note past its
    /// lengths; `FieldTooLarge` for a suggestion past 256 KB in all.
    pub fn suggest(&mut self, id: CardId, suggestion: Suggestion) -> Result<bool> {
        check(&suggestion.note)?;
        // Read and written in one write transaction: a Keep another program
        // commits between them would otherwise let this change in unseen.
        self.in_write(|lib| {
            lib.require_live(Table::Cards, id.as_uuid(), "card")?;
            let (draft, before) = lib.waiting(id.as_uuid())?.unwrap_or_default();
            let Suggestion { front, back, extra, tags, note } = suggestion;
            if draft.is_some() {
                // A suggestion an earlier build left on a draft is taken in
                // first, under the new change: Keep then keeps what shows.
                let held = from_optional_json::<Suggestion>(before.as_deref())?;
                let held = held.as_ref();
                let mut fields = Vec::new();
                fields.extend(front.or_else(|| held.and_then(|h| h.front.clone())).map(CardField::Front));
                fields.extend(back.or_else(|| held.and_then(|h| h.back.clone())).map(CardField::Back));
                fields.extend(extra.or_else(|| held.and_then(|h| h.extra.clone())).map(CardField::Extra));
                fields.extend(tags.or_else(|| held.and_then(|h| h.tags.clone())).map(CardField::Tags));
                if held.is_some() {
                    fields.push(CardField::Suggestion(None));
                }
                return lib.edit_card(id, fields).map(|()| true);
            }
            let merged = match from_optional_json::<Suggestion>(before.as_deref())? {
                Some(was) => {
                    let merged = Suggestion {
                        front: front.or(was.front),
                        back: back.or(was.back),
                        extra: extra.or(was.extra),
                        tags: tags.or(was.tags),
                        note: DraftNote { by: both(&was.note.by, note.by), ..note },
                    };
                    if merged.bytes() > MAX_FIELD_BYTES {
                        return Err(CoreError::InvalidInput(
                            "This change and the one already waiting on this card are too large together; the person can keep or discard the waiting one first.".into(),
                        ));
                    }
                    merged
                }
                None => Suggestion { front, back, extra, tags, note },
            };
            lib.commit(vec![Op::SetCard { id, fields: vec![CardField::Suggestion(Some(merged))] }]).map(|_| false)
        })
    }

    /// Keeps drafts (they become ordinary cards) and suggested changes (their
    /// fields replace the card's), in one commit. A card that is neither is
    /// left alone; one deleted meanwhile is counted `gone`.
    ///
    /// # Errors
    /// Database or decoding errors.
    pub fn keep_drafts(&mut self, ids: &[CardId]) -> Result<KeepCounts> {
        self.keep_drafts_seen(ids, &HashMap::new())
    }

    /// [`Library::keep_drafts`], leaving waiting each card whose
    /// [`Library::waiting_version`] is no longer the one `shown` gives it:
    /// the person keeps only what they saw. Cards `shown` doesn't name are
    /// kept whatever they hold.
    ///
    /// # Errors
    /// Database or decoding errors.
    pub fn keep_drafts_seen(
        &mut self,
        ids: &[CardId],
        shown: &HashMap<CardId, String>,
    ) -> Result<KeepCounts> {
        self.in_write(|lib| {
            let mut counts = KeepCounts::default();
            let mut ops = Vec::new();
            // Each card once, though it is named twice.
            let mut seen = HashSet::new();
            for &id in ids.iter().filter(|id| seen.insert(**id)) {
                let Some((draft, suggestion)) = lib.waiting(id.as_uuid())? else {
                    counts.gone += 1;
                    continue;
                };
                // Nothing waits on it now (kept or discarded meanwhile): left alone.
                if draft.is_none() && suggestion.is_none() {
                    continue;
                }
                if lib.changed_since(id, shown)? {
                    counts.changed += 1;
                    continue;
                }
                let mut fields = Vec::new();
                if draft.is_some() {
                    counts.drafts += 1;
                    fields.push(CardField::Draft(None));
                }
                if let Some(change) = from_optional_json::<Suggestion>(suggestion.as_deref())? {
                    counts.suggestions += 1;
                    let mut content = Vec::new();
                    content.extend(change.front.map(CardField::Front));
                    content.extend(change.back.map(CardField::Back));
                    content.extend(change.extra.map(CardField::Extra));
                    content.extend(change.tags.map(CardField::Tags));
                    fields.extend(lib.changed(Table::Cards, id.as_uuid(), content, |f| {
                        Ok((f.name(), card_field_value(f)?))
                    })?);
                    fields.push(CardField::Suggestion(None));
                }
                if !fields.is_empty() {
                    ops.push(Op::SetCard { id, fields });
                }
            }
            if !ops.is_empty() {
                lib.commit(ops)?;
            }
            Ok(counts)
        })
    }

    /// Discards drafts (deleted together, so one restore brings them back)
    /// and suggested changes (the card stays as it is), in one commit.
    ///
    /// # Errors
    /// Database errors.
    pub fn discard_drafts(&mut self, ids: &[CardId]) -> Result<KeepCounts> {
        self.discard_drafts_seen(ids, &HashMap::new())
    }

    /// [`Library::discard_drafts`], leaving waiting each card that changed
    /// since `shown`'s version of it, as [`Library::keep_drafts_seen`].
    ///
    /// # Errors
    /// Database errors.
    pub fn discard_drafts_seen(
        &mut self,
        ids: &[CardId],
        shown: &HashMap<CardId, String>,
    ) -> Result<KeepCounts> {
        self.in_write(|lib| {
            let mut counts = KeepCounts::default();
            let mut ops = Vec::new();
            // Each card once, though it is named twice.
            let mut seen = HashSet::new();
            for &id in ids.iter().filter(|id| seen.insert(**id)) {
                let Some((draft, suggestion)) = lib.waiting(id.as_uuid())? else {
                    counts.gone += 1;
                    continue;
                };
                // Nothing waits on it now (kept or discarded meanwhile): left alone.
                if draft.is_none() && suggestion.is_none() {
                    continue;
                }
                if lib.changed_since(id, shown)? {
                    counts.changed += 1;
                    continue;
                }
                if draft.is_some() {
                    counts.drafts += 1;
                    ops.push(Op::Delete { target: EntityRef::Card(id), batch: None });
                } else if suggestion.is_some() {
                    counts.suggestions += 1;
                    ops.push(Op::SetCard { id, fields: vec![CardField::Suggestion(None)] });
                }
            }
            if !ops.is_empty() {
                lib.commit(ops)?;
            }
            Ok(counts)
        })
    }

    /// How many drafts and suggested changes are waiting.
    ///
    /// # Errors
    /// Database errors.
    pub fn drafts(&self) -> Result<DraftCounts> {
        let (drafts, suggestions) = self
            .conn
            .prepare_cached(
                "SELECT COUNT(draft), COUNT(suggestion) FROM cards INDEXED BY cards_waiting
                 WHERE live = 1 AND (draft IS NOT NULL OR suggestion IS NOT NULL)",
            )?
            .query_row([], |r| Ok((r.get::<_, u32>(0)?, r.get::<_, u32>(1)?)))?;
        Ok(DraftCounts { drafts, suggestions })
    }

    /// The live rows whose number for AnkiConnect tools is `id`: almost
    /// always one, none for a number nothing has.
    ///
    /// # Errors
    /// Database errors.
    pub fn by_api_id(&self, table: ApiTable, id: i64) -> Result<Vec<Uuid>> {
        let table = match table {
            ApiTable::Collections => "collections",
            ApiTable::Decks => "decks",
            ApiTable::Cards => "cards",
        };
        let sql = format!("SELECT id FROM {table} WHERE api_id = ?1 AND live = 1 ORDER BY id");
        Ok(self
            .conn
            .prepare_cached(&sql)?
            .query_map(params![id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// [`waiting_mark`] of a live card as it is now, read in one statement
    /// (so inside a write it sees what that write would change); `None` if
    /// the card isn't live and whole.
    ///
    /// # Errors
    /// Database or decoding errors.
    pub fn waiting_version(&self, id: CardId) -> Result<Option<String>> {
        let row = self
            .conn
            .prepare_cached(
                "SELECT kind, front, back, extra, tags, choices, draft, suggestion
                 FROM cards WHERE id = ?1 AND live = 1 AND deck IS NOT NULL AND kind IS NOT NULL",
            )?
            .query_row(params![id.as_uuid()], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    [r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?],
                    (r.get::<_, String>(4)?, r.get::<_, String>(5)?),
                    (r.get::<_, Option<String>>(6)?, r.get::<_, Option<String>>(7)?),
                ))
            })
            .optional()?;
        let Some((kind, [front, back, extra], (tags, choices), (draft, suggestion))) = row else {
            return Ok(None);
        };
        Ok(Some(mark(&Shown {
            kind: kind_from_text(&kind)?,
            fields: [&front, &back, &extra],
            tags: &list_from_json(&tags)?,
            choices: &list_from_json(&choices)?,
            draft: from_optional_json::<DraftNote>(draft.as_deref())?.as_ref(),
            suggestion: from_optional_json::<Suggestion>(suggestion.as_deref())?.as_ref(),
        })?))
    }

    /// Whether `shown` names a version of `id` it no longer has.
    fn changed_since(&self, id: CardId, shown: &HashMap<CardId, String>) -> Result<bool> {
        let Some(was) = shown.get(&id) else { return Ok(false) };
        Ok(self.waiting_version(id)?.as_ref() != Some(was))
    }

    /// Whether a live card is itself a draft; false for any other card.
    ///
    /// # Errors
    /// Database errors.
    pub fn is_draft(&self, id: CardId) -> Result<bool> {
        Ok(self.waiting(id.as_uuid())?.is_some_and(|(draft, _)| draft.is_some()))
    }

    /// A live card's draft and suggestion, or `None` if it isn't live.
    fn waiting(&self, card: Uuid) -> Result<Option<Waiting>> {
        Ok(self
            .conn
            .prepare_cached("SELECT draft, suggestion FROM cards WHERE id = ?1 AND live = 1")?
            .query_row(params![card], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?)
    }
}

/// A short mark of everything Drafts shows of `card` (its kind, fields,
/// tags, choices, draft and suggestion), which changes whenever any of
/// them does. Made from the card as read, so it names exactly what showed;
/// [`Library::waiting_version`] makes the same mark from the card now.
///
/// # Errors
/// When a suggestion or note can't be written out, which a read card's can.
pub fn waiting_mark(card: &CardDetail) -> Result<String> {
    mark(&Shown {
        kind: card.kind,
        fields: [&card.front, &card.back, &card.extra],
        tags: &card.tags,
        choices: &card.choices,
        draft: card.draft.as_ref(),
        suggestion: card.suggestion.as_ref(),
    })
}

/// What a Drafts mark is made from.
struct Shown<'a> {
    kind: CardKind,
    fields: [&'a str; 3],
    tags: &'a [String],
    choices: &'a [String],
    draft: Option<&'a DraftNote>,
    suggestion: Option<&'a Suggestion>,
}

fn mark(shown: &Shown<'_>) -> Result<String> {
    let json = |e: serde_json::Error| CoreError::InvalidInput(format!("a waiting card can't be marked: {e}"));
    let parts = [
        kind_text(shown.kind).to_owned(),
        shown.fields[0].to_owned(),
        shown.fields[1].to_owned(),
        shown.fields[2].to_owned(),
        serde_json::to_string(shown.tags).map_err(json)?,
        serde_json::to_string(shown.choices).map_err(json)?,
        serde_json::to_string(&shown.draft).map_err(json)?,
        serde_json::to_string(&shown.suggestion).map_err(json)?,
    ];
    let mut hash = Sha256::new();
    for part in parts {
        // Each part's length first, so no two cards run together alike.
        hash.update((part.len() as u64).to_le_bytes());
        hash.update(part.as_bytes());
    }
    Ok(super::search::to_hex(hash.finalize()[..12].iter().copied()))
}

/// Who a merged suggestion is from: both, when a second assistant adds to
/// the first's, within the length a name may have.
fn both(earlier: &str, later: String) -> String {
    if earlier.split(" and ").any(|by| by == later) {
        return earlier.to_owned();
    }
    let joined = format!("{earlier} and {later}");
    if joined.chars().count() <= DRAFT_BY_CHARS { joined } else { later }
}
