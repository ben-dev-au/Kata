// SPDX-License-Identifier: AGPL-3.0-or-later
//! The editor's commands: adding cards, reading one to edit and saving it
//! without losing a change made elsewhere meanwhile, images, and the deck's
//! code language.

use kata_core::CoreError;
use kata_core::event::{CardField, DeckField, MAX_FIELD_BYTES};
use kata_core::ids::{CardId, DeckId};
use kata_core::model::{CardKind, NewCard, StudyMode};
use kata_core::store::{EditOutcome, EditStamp, EditableCard, Library, StudyPrompt};
use serde::{Deserialize, Serialize};

use super::{CommandError, card_id, deck_id};

/// The longest deck code language name, in bytes.
pub const MAX_LANGUAGE: usize = 32;

/// A field the editor writes, named when it is too large.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FieldName {
    Front,
    Back,
    Extra,
    Choices,
    /// An image past `MEDIA_BYTES`.
    Image,
}

/// A card to add, as the editor sends it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CardInput {
    pub kind: CardKind,
    pub front: String,
    pub back: String,
    pub extra: String,
    pub choices: Vec<String>,
}

/// What an edit changes; a field left out is left as it is.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CardEdit {
    pub deck: Option<String>,
    pub kind: Option<CardKind>,
    pub front: Option<String>,
    pub back: Option<String>,
    pub extra: Option<String>,
    pub choices: Option<Vec<String>>,
    /// Nice to learn by its own mark (decision 83).
    pub nice: Option<bool>,
}

/// A card as the editor shows it. `seen` goes back with the next edit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditableCardView {
    pub id: CardId,
    pub deck: DeckId,
    pub kind: CardKind,
    pub front: String,
    pub back: String,
    pub extra: String,
    pub choices: Vec<String>,
    pub nice: bool,
    pub seen: String,
}

impl From<EditableCard> for EditableCardView {
    fn from(card: EditableCard) -> Self {
        Self {
            id: card.id,
            deck: card.deck,
            kind: card.kind,
            front: card.front,
            back: card.back,
            extra: card.extra,
            choices: card.choices,
            nice: card.nice,
            seen: card.seen.token(),
        }
    }
}

/// What saving an edit did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum EditOutcomeView {
    /// Saved; the next edit goes with `seen`.
    Saved { seen: String },
    /// A field it sets changed since it was read (or the kind, for its
    /// text), so nothing was written: the card now.
    ChangedElsewhere { card: EditableCardView },
    /// Deleted since it was read; nothing was written.
    Gone,
}

/// Refuse a field past 256 KB by its name, before the core's own check,
/// which can't say which field.
fn fits(field: FieldName, bytes: usize) -> Result<(), CommandError> {
    if bytes > MAX_FIELD_BYTES { Err(CommandError::TooLarge { field }) } else { Ok(()) }
}

fn list_bytes(items: &[String]) -> usize {
    items.iter().map(String::len).sum()
}

/// Refuse a card with a field past 256 KB, by the field's name.
fn check(card: &CardInput) -> Result<(), CommandError> {
    fits(FieldName::Front, card.front.len())?;
    fits(FieldName::Back, card.back.len())?;
    fits(FieldName::Extra, card.extra.len())?;
    fits(FieldName::Choices, list_bytes(&card.choices))
}

/// A card's fields as HTML, for the editor's preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardPreviewView {
    pub front_html: String,
    pub back_html: String,
    pub extra_html: String,
    pub choices_html: Vec<String>,
}

/// Render `card` as it will be studied, without storing it.
///
/// # Errors
/// `TooLarge` naming a field past 256 KB.
pub fn preview_card(lib: &Library, card: &CardInput) -> Result<CardPreviewView, CommandError> {
    check(card)?;
    let html = lib.preview_card(card.kind, &card.front, &card.back, &card.extra, &card.choices);
    Ok(CardPreviewView {
        front_html: html.front,
        back_html: html.back,
        extra_html: html.extra,
        choices_html: html.choices,
    })
}

/// Add `cards` to the deck in one change; their ids.
///
/// # Errors
/// `BadId`; `TooLarge` naming a field past 256 KB; `Gone` for a deck
/// deleted since it was shown; the library's own errors.
pub fn add_cards(lib: &mut Library, deck: &str, cards: Vec<CardInput>) -> Result<Vec<String>, CommandError> {
    let deck = deck_id(deck)?;
    for card in &cards {
        check(card)?;
    }
    let cards = cards
        .into_iter()
        .map(|c| {
            (NewCard { kind: c.kind, front: c.front, back: c.back, extra: c.extra, tags: vec![] }, c.choices)
        })
        .collect();
    let ids = lib.add_cards_with_choices(deck, cards).map_err(CommandError::or_gone)?;
    Ok(ids.into_iter().map(|id| id.to_string()).collect())
}

/// The card as the editor shows it, or `None` when missing or deleted.
///
/// # Errors
/// `BadId`; the library's own errors.
pub fn card_for_edit(lib: &Library, id: &str) -> Result<Option<EditableCardView>, CommandError> {
    Ok(lib.card_for_edit(card_id(id)?)?.map(EditableCardView::from))
}

/// Save `edit` to the card if none of the fields it sets changed since the
/// read that gave `seen` (decision 101): see `Library::edit_card_if`.
///
/// # Errors
/// `BadId`; `BadInput` for a `seen` no read gave; `TooLarge` naming a
/// field past 256 KB; `Gone` for a deck it is moved to that was deleted
/// since it was shown; the library's own errors.
pub fn edit_card(
    lib: &mut Library,
    id: &str,
    seen: &str,
    edit: CardEdit,
) -> Result<EditOutcomeView, CommandError> {
    let (id, seen, fields) = checked_edit(id, seen, edit)?;
    write_edit(lib, id, &seen, fields)
}

/// An edit checked before it is written: the card, its `seen` and the
/// fields it sets.
///
/// # Errors
/// As [`edit_card`] before anything is written.
pub(crate) fn checked_edit(
    id: &str,
    seen: &str,
    edit: CardEdit,
) -> Result<(CardId, String, Vec<CardField>), CommandError> {
    let id = card_id(id)?;
    EditStamp::from_token(seen)?;
    let mut fields = Vec::new();
    if let Some(deck) = edit.deck {
        fields.push(CardField::Deck(deck_id(&deck)?));
    }
    if let Some(kind) = edit.kind {
        fields.push(CardField::Kind(kind));
    }
    for (name, text, field) in [
        (FieldName::Front, edit.front, CardField::Front as fn(String) -> CardField),
        (FieldName::Back, edit.back, CardField::Back),
        (FieldName::Extra, edit.extra, CardField::Extra),
    ] {
        if let Some(text) = text {
            fits(name, text.len())?;
            fields.push(field(text));
        }
    }
    if let Some(choices) = edit.choices {
        fits(FieldName::Choices, list_bytes(&choices))?;
        fields.push(CardField::Choices(choices));
    }
    if let Some(nice) = edit.nice {
        fields.push(CardField::Nice(nice));
    }
    Ok((id, seen.to_owned(), fields))
}

/// Write checked `fields` to card `id` if none of them changed since `seen`.
///
/// # Errors
/// `BadInput` for a `seen` no read gave; `Gone` for a deck it is moved to
/// that was deleted since it was shown; the library's own errors.
pub(crate) fn write_edit(
    lib: &mut Library,
    id: CardId,
    seen: &str,
    fields: Vec<CardField>,
) -> Result<EditOutcomeView, CommandError> {
    let seen = EditStamp::from_token(seen)?;
    // A missing card is `Gone` in the outcome; `NotFound` here is the deck
    // it was moved to, deleted since it was shown.
    Ok(match lib.edit_card_if(id, &seen, fields).map_err(CommandError::or_gone)? {
        EditOutcome::Saved { seen } => EditOutcomeView::Saved { seen: seen.token() },
        EditOutcome::ChangedElsewhere(card) => EditOutcomeView::ChangedElsewhere { card: card.into() },
        EditOutcome::Gone => EditOutcomeView::Gone,
    })
}

/// Keep an image; its path for a card, `media/<name>`.
///
/// # Errors
/// `NotAnImage` for any type but PNG, JPEG, GIF and WebP; `TooLarge` past
/// 20 MB; `Failed` if it can't be written (or the library keeps none).
pub fn add_media(lib: &mut Library, bytes: &[u8]) -> Result<String, CommandError> {
    if kata_core::store::ImageKind::of(bytes).is_none() {
        return Err(CommandError::NotAnImage);
    }
    lib.add_media(bytes).map_err(|e| match e {
        CoreError::FieldTooLarge { .. } => CommandError::TooLarge { field: FieldName::Image },
        e => CommandError::Failed { message: e.to_string() },
    })
}

/// Set the language new code blocks in the deck start in; empty for none.
/// A language is a short lower-case name (`rust`, `c++`).
///
/// # Errors
/// `BadId`; `BadInput` for anything else; `Gone` for a deck deleted since
/// it was shown; the library's own errors.
pub fn set_deck_language(lib: &mut Library, deck: &str, language: &str) -> Result<(), CommandError> {
    let deck = deck_id(deck)?;
    let named = language.len() <= MAX_LANGUAGE
        && language.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'+' | b'#' | b'-' | b'_'));
    if !named {
        return Err(CommandError::BadInput { message: "a code language is a short lower-case name".into() });
    }
    lib.set_deck(deck, vec![DeckField::CodeLanguage(language.to_owned())]).map_err(CommandError::or_gone)
}

/// What `mode` asks of one card now, as a session shows it.
///
/// # Errors
/// `BadId`; the library's own errors.
pub fn study_card(lib: &Library, id: &str, mode: StudyMode) -> Result<Vec<StudyPrompt>, CommandError> {
    Ok(lib.study_card(card_id(id)?, mode)?)
}
