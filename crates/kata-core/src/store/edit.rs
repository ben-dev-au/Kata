// SPDX-License-Identifier: AGPL-3.0-or-later
//! Reading a card to edit it, and saving an edit only if nothing changed the
//! card since it was read: another window, or another device through sync,
//! may have changed it meanwhile, and an edit must never overwrite that
//! unseen.

use std::num::NonZeroU16;

use rusqlite::{OptionalExtension, params};
use uuid::Uuid;

use super::Library;
use super::codec::{hlc_from_key, hlc_key, kind_from_text, list_from_json};
use super::render::{self, CardText};
use super::search::{from_hex, to_hex};
use crate::clock::Hlc;
use crate::event::CardField;
use crate::ids::{CardId, DeckId};
use crate::model::CardKind;
use crate::{CoreError, Result};

/// The fields an editor shows and writes. A change to any of them since a
/// read means an edit from that read would overwrite something unseen;
/// suspending, tags and reviews don't count.
const EDITED: &str = "('deck', 'kind', 'front', 'back', 'extra', 'choices')";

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
    /// When any of its edited fields last changed: save from here.
    pub changed_at: Hlc,
}

/// What saving an edit did.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum EditOutcome {
    /// Saved (or there was nothing to change). The next save starts from
    /// `changed_at`.
    Saved { changed_at: Hlc },
    /// The card changed since it was read; nothing was written. This is
    /// the card now, to show beside the edit.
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

impl Hlc {
    /// The reading as text the webview can hold and send back unchanged:
    /// lower-case hex.
    #[must_use]
    pub fn token(&self) -> String {
        to_hex(hlc_key(self))
    }

    /// A reading from `token`.
    ///
    /// # Errors
    /// `InvalidInput` for text `token` never gave.
    pub fn from_token(token: &str) -> Result<Self> {
        let bytes = from_hex(token).ok_or_else(|| CoreError::InvalidInput("not a clock reading".into()))?;
        hlc_from_key(&bytes)
    }
}

impl Library {
    /// A live, complete card as the editor shows it, or `None`.
    ///
    /// # Errors
    /// Database or decoding errors.
    pub fn card_for_edit(&self, id: CardId) -> Result<Option<EditableCard>> {
        let row = self
            .conn
            .prepare_cached(&format!(
                "SELECT deck, kind, front, back, extra, choices,
                   (SELECT MAX(hlc) FROM field_clocks WHERE entity = c.id AND field IN {EDITED})
                 FROM cards c WHERE id = ?1 AND live = 1 AND deck IS NOT NULL AND kind IS NOT NULL"
            ))?
            .query_row(params![id.as_uuid()], |r| {
                Ok((
                    r.get::<_, Uuid>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, Vec<u8>>(6)?,
                ))
            })
            .optional()?;
        let Some((deck, kind, front, back, extra, choices, changed)) = row else {
            return Ok(None);
        };
        Ok(Some(EditableCard {
            id,
            deck: DeckId::from_uuid(deck),
            kind: kind_from_text(&kind)?,
            front,
            back,
            extra,
            choices: list_from_json(&choices)?,
            changed_at: hlc_from_key(&changed)?,
        }))
    }

    /// Save `fields` to card `id` if none of its edited fields changed
    /// after `seen` (the `changed_at` of the read the edit started from).
    /// `edit_card` stays for importers, which have no read to start from.
    ///
    /// # Errors
    /// `FieldTooLarge` past 256 KB, `NotFound` for a deck it is moved to
    /// that isn't live; database errors.
    pub fn edit_card_if(&mut self, id: CardId, seen: Hlc, fields: Vec<CardField>) -> Result<EditOutcome> {
        let Some(now) = self.card_for_edit(id)? else {
            return Ok(EditOutcome::Gone);
        };
        if now.changed_at > seen {
            return Ok(EditOutcome::ChangedElsewhere(now));
        }
        self.edit_card(id, fields)?;
        let changed_at = self.card_for_edit(id)?.map_or(now.changed_at, |card| card.changed_at);
        Ok(EditOutcome::Saved { changed_at })
    }
}
