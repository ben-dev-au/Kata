// SPDX-License-Identifier: AGPL-3.0-or-later
//! Reading a card to edit it, and saving an edit only if none of the fields
//! it sets changed since it was read: another window, or another device
//! through sync, may have changed the card meanwhile, and an edit must never
//! overwrite that unseen. A change to another field stands beside it.

use std::num::NonZeroU16;

use rusqlite::{OptionalExtension, params};
use uuid::Uuid;

use super::Library;
use super::codec::{HLC_KEY_LEN, hlc_from_key, hlc_key, kind_from_text, list_from_json};
use super::queries::parse_key;
use super::render::{self, CardText};
use super::search::{from_hex, to_hex};
use crate::clock::Hlc;
use crate::event::CardField;
use crate::ids::{CardId, DeckId, DeviceId, PromptKey};
use crate::model::CardKind;
use crate::{CoreError, Result};

/// The fields an editor shows and writes, its nice-to-learn mark and tags
/// among them. A change to any of them since a read means an edit from that
/// read would overwrite something unseen; suspending and reviews don't
/// count.
const EDITED: &str = "('deck', 'kind', 'front', 'back', 'extra', 'choices', 'nice', 'tags')";
/// The same fields, in the order a stamp holds their clocks. A new one goes
/// last, as stamps kept by older versions end where they did, and with it
/// goes a new version of the app's file of kept writes (`UNSAVED_VERSION`),
/// as an older version can't read the longer stamp.
const EDITED_ORDER: [&str; 8] = ["deck", "kind", "front", "back", "extra", "choices", "nice", "tags"];
/// How many of them the shortest stamp still taken holds: an unsaved edit
/// kept on disk before tags were edited.
const OLDEST_STAMP: usize = 7;

/// What an edit started from: the clock of each field the editor writes.
/// One of them differing later means that field changed unseen, even by a
/// change older than the read (sync can bring one late, and it may win its
/// field), which the newest clock alone would miss.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct EditStamp(Vec<Option<Hlc>>);

/// A card as the editor shows it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct EditableCard {
    pub id: CardId,
    pub deck: DeckId,
    pub kind: CardKind,
    pub front: String,
    pub back: String,
    pub extra: String,
    pub choices: Vec<String>,
    /// Nice to learn by its own mark (not its deck's).
    pub nice: bool,
    pub tags: Vec<String>,
    /// Every question of it ever studied, in card order: those it no longer
    /// asks too, as their progress comes back with them.
    pub studied: Vec<PromptKey>,
    /// Each edited field's clock at this read: save from here.
    pub seen: EditStamp,
}

/// What saving an edit did.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum EditOutcome {
    /// Saved (or there was nothing to change). The next save starts from
    /// `seen`.
    Saved { seen: EditStamp },
    /// A field the edit sets changed since it was read (or the kind, for
    /// its text); nothing was written. This is the card now, to show
    /// beside the edit.
    ChangedElsewhere(EditableCard),
    /// The card was deleted since it was read; nothing was written.
    Gone,
}

/// A card's fields as HTML, rendered as they would be stored.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct CardPreview {
    pub front: String,
    pub back: String,
    pub extra: String,
    pub choices: Vec<String>,
    /// Cloze numbers on the front that sit where they can't be hidden.
    pub unhideable_clozes: Vec<NonZeroU16>,
}

impl Library {
    /// Render a card that need not be stored, such as one being written,
    /// exactly as a stored one renders. Nothing is written.
    #[must_use]
    pub fn preview_card(
        &self,
        kind: CardKind,
        front: &str,
        back: &str,
        extra: &str,
        choices: &[String],
    ) -> CardPreview {
        let (html, _) = render::render(&self.renderer, &CardText { kind, front, back, extra, choices });
        CardPreview {
            front: html.front,
            back: html.back,
            extra: html.extra,
            choices: html.choices,
            unhideable_clozes: html.unhideable,
        }
    }
}

impl EditStamp {
    /// The stamp as text the webview can hold and send back unchanged:
    /// lower-case hex, a presence byte and a clock for each field.
    #[must_use]
    pub fn token(&self) -> String {
        let mut bytes = Vec::with_capacity(self.0.len() * (1 + HLC_KEY_LEN));
        for clock in &self.0 {
            match clock {
                Some(hlc) => {
                    bytes.push(1);
                    bytes.extend_from_slice(&hlc_key(hlc));
                }
                None => bytes.extend_from_slice(&[0; 1 + HLC_KEY_LEN]),
            }
        }
        to_hex(bytes)
    }

    /// A stamp from `token`, or from an older version's, which held fewer
    /// fields: those it never read have no clock.
    ///
    /// # Errors
    /// `InvalidInput` for text `token` never gave.
    pub fn from_token(token: &str) -> Result<Self> {
        let bad = || CoreError::InvalidInput("not an edit stamp".into());
        let bytes = from_hex(token).ok_or_else(bad)?;
        let each = 1 + HLC_KEY_LEN;
        if bytes.len() % each != 0 || !(OLDEST_STAMP..=EDITED_ORDER.len()).contains(&(bytes.len() / each)) {
            return Err(bad());
        }
        let mut clocks = bytes
            .chunks(each)
            .map(|chunk| match chunk.split_first() {
                Some((1, key)) => hlc_from_key(key).map(Some).map_err(|_| bad()),
                Some((0, key)) if key.iter().all(|b| *b == 0) => Ok(None),
                _ => Err(bad()),
            })
            .collect::<Result<Vec<_>>>()?;
        clocks.resize(EDITED_ORDER.len(), None);
        Ok(Self(clocks))
    }
}

impl Library {
    /// A live, complete card as the editor shows it, or `None`.
    ///
    /// # Errors
    /// Database or decoding errors.
    pub fn card_for_edit(&self, id: CardId) -> Result<Option<EditableCard>> {
        // The fields and their clocks from one moment of the file, so a
        // change committed between the two reads can't pair old text with
        // a new stamp.
        let snapshot = self.read_snapshot()?;
        let card = self.editable(id);
        drop(snapshot);
        card
    }

    /// The card's front as last written, deleted since or not, to name it
    /// by; `None` for a card never known here.
    ///
    /// # Errors
    /// Database errors.
    pub fn last_front(&self, id: CardId) -> Result<Option<String>> {
        Ok(self
            .conn
            .prepare_cached("SELECT front FROM cards WHERE id = ?1")?
            .query_row(params![id.as_uuid()], |r| r.get(0))
            .optional()?)
    }

    /// The card as `card_for_edit` gives it, read through whatever
    /// transaction the caller holds.
    fn editable(&self, id: CardId) -> Result<Option<EditableCard>> {
        let row = self
            .conn
            .prepare_cached(
                "SELECT deck, kind, front, back, extra, choices, nice, tags
                 FROM cards c WHERE id = ?1 AND live = 1 AND deck IS NOT NULL AND kind IS NOT NULL",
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
        let Some((deck, kind, front, back, extra, choices, nice, tags)) = row else {
            return Ok(None);
        };
        let seen = self.edit_stamp(id)?;
        Ok(Some(EditableCard {
            id,
            deck: DeckId::from_uuid(deck),
            kind: kind_from_text(&kind)?,
            front,
            back,
            extra,
            choices: list_from_json(&choices)?,
            nice,
            tags: list_from_json(&tags)?,
            studied: self.ever_studied(id)?,
            seen,
        }))
    }

    /// Every prompt of a card with a review behind it, asked now or not.
    fn ever_studied(&self, id: CardId) -> Result<Vec<PromptKey>> {
        self.conn
            .prepare_cached(
                "SELECT key FROM prompts WHERE card = ?1 AND last_review IS NOT NULL ORDER BY ord",
            )?
            .query_map(params![id.as_uuid()], |r| r.get::<_, String>(0))?
            .map(|key| parse_key(&key?))
            .collect()
    }

    /// Each edited field's clock now.
    fn edit_stamp(&self, id: CardId) -> Result<EditStamp> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT field, hlc FROM field_clocks WHERE entity = ?1 AND field IN {EDITED}"
        ))?;
        let rows =
            stmt.query_map(params![id.as_uuid()], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?)))?;
        let mut clocks = vec![None; EDITED_ORDER.len()];
        for row in rows {
            let (field, key) = row?;
            if let Some(at) = EDITED_ORDER.iter().position(|f| *f == field) {
                clocks[at] = Some(hlc_from_key(&key)?);
            }
        }
        Ok(EditStamp(clocks))
    }

    /// The stamp an edit of card `id`, from the read that gave `seen`, left
    /// when `writer` wrote it as its changes after its `after`th: the read's
    /// clocks, each field those changes set taking their clock. Unlike the
    /// card's stamp now, a change made since (by sync, or another writer)
    /// isn't in it, so an edit going on from it still meets that change.
    /// For an edit known written by `writer`, which wrote nothing after it.
    ///
    /// # Errors
    /// Database or decoding errors.
    pub fn stamp_left_by(
        &self,
        id: CardId,
        seen: &EditStamp,
        writer: DeviceId,
        after: u64,
    ) -> Result<EditStamp> {
        let mut clocks = seen.0.clone();
        for event in self.events_between(writer, after.saturating_add(1), u64::MAX, usize::MAX)? {
            let crate::event::Op::SetCard { id: card, fields } = &event.op else { continue };
            if *card != id {
                continue;
            }
            for field in fields {
                if let Some(at) = EDITED_ORDER.iter().position(|f| *f == field.name()) {
                    clocks[at] = Some(event.hlc);
                }
            }
        }
        Ok(EditStamp(clocks))
    }

    /// Save `fields` to card `id` if none of the fields it sets changed
    /// since the read that gave `seen`, field by field: a change made
    /// meanwhile to another field stands beside this one (decision 101).
    /// A change of kind meets any change of the card's text, and the
    /// reverse, as the kind says how the text reads. The stamp saving
    /// gives is the read's, moved on only for the fields saved: a change
    /// made meanwhile to another field, never seen, is still met by a
    /// later edit of that field from it.
    /// `edit_card` stays for importers, which have no read to start from.
    ///
    /// # Errors
    /// `FieldTooLarge` past 256 KB, `NotFound` for a deck it is moved to
    /// that isn't live; database errors.
    pub fn edit_card_if(
        &mut self,
        id: CardId,
        seen: &EditStamp,
        fields: Vec<CardField>,
    ) -> Result<EditOutcome> {
        let set: Vec<usize> = fields.iter().filter_map(|field| edited_at(field.name())).collect();
        // The check, the write and the new stamp in one write transaction:
        // a change another program commits can't land between them.
        self.in_write(|lib| {
            let Some(now) = lib.editable(id)? else {
                return Ok(EditOutcome::Gone);
            };
            if met(&set).any(|at| now.seen.0.get(at) != seen.0.get(at)) {
                return Ok(EditOutcome::ChangedElsewhere(now));
            }
            lib.edit_card(id, fields)?;
            let after = lib.edit_stamp(id)?;
            let mut left = seen.0.clone();
            for &at in &set {
                if let (Some(clock), Some(new)) = (left.get_mut(at), after.0.get(at)) {
                    *clock = *new;
                }
            }
            Ok(EditOutcome::Saved { seen: EditStamp(left) })
        })
    }
}

/// Where the edited field `name` is in a stamp, if it is one.
fn edited_at(name: &str) -> Option<usize> {
    EDITED_ORDER.iter().position(|f| *f == name)
}

/// The fields whose change since a read stops an edit setting the fields
/// at `set`: those, and, as the kind says how the text reads, the kind for
/// any text and the text for the kind.
fn met(set: &[usize]) -> impl Iterator<Item = usize> + '_ {
    let kind = edited_at("kind");
    let text: Vec<usize> = TEXT.iter().filter_map(|name| edited_at(name)).collect();
    let sets_text = set.iter().any(|at| text.contains(at));
    let sets_kind = set.iter().any(|at| Some(*at) == kind);
    let also: Vec<usize> = match (sets_kind, sets_text) {
        (true, _) => text,
        (false, true) => kind.into_iter().collect(),
        (false, false) => vec![],
    };
    set.iter().copied().chain(also)
}

/// The fields of a card's text, which its kind says how to read.
const TEXT: [&str; 4] = ["front", "back", "extra", "choices"];
