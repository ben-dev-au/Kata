// SPDX-License-Identifier: AGPL-3.0-or-later
//! Cards as they arrive, from the editor or another app, and the checks
//! every one passes before it is written: each field within 256 KB, named
//! when it isn't, and tags one word each.

use std::collections::HashSet;

use kata_core::event::{CardField, MAX_FIELD_BYTES};
use kata_core::ids::DeckId;
use kata_core::model::CardKind;
use kata_render::Picture;
use serde::{Deserialize, Serialize};

use crate::names::MAX_NAME_CHARS;

/// The most cards one request adds.
pub const MAX_CARDS: usize = 1_000;

/// The most ids, or fronts, one request names.
pub const MAX_IDS: usize = 10_000;

/// A field a card is written with, named when it is too large.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FieldName {
    Front,
    Back,
    Extra,
    Choices,
    Tags,
    /// An image past `MEDIA_BYTES`.
    Image,
}

impl FieldName {
    /// The field's name in a sentence.
    #[must_use]
    pub const fn words(self) -> &'static str {
        match self {
            Self::Front => "front",
            Self::Back => "back",
            Self::Extra => "extra",
            Self::Choices => "choices",
            Self::Tags => "tags",
            Self::Image => "image",
        }
    }
}

/// A field past its limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooLarge {
    pub field: FieldName,
}

const fn basic() -> CardKind {
    CardKind::Basic
}

/// A card to add. The editor sends every field; another app may leave out
/// all but the front and back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CardInput {
    #[serde(default = "basic")]
    pub kind: CardKind,
    pub front: String,
    pub back: String,
    #[serde(default)]
    pub extra: String,
    #[serde(default)]
    pub choices: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
}

/// What an edit changes; a field left out is left as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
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
    pub tags: Option<Vec<String>>,
}

/// Refuses a field past 256 KB, by its name, before the core's own check,
/// which can't say which field.
///
/// # Errors
/// `TooLarge` naming `field`.
pub const fn fits(field: FieldName, bytes: usize) -> Result<(), TooLarge> {
    if bytes > MAX_FIELD_BYTES { Err(TooLarge { field }) } else { Ok(()) }
}

/// A list's size as a field: its items' bytes together.
#[must_use]
pub fn list_bytes(items: &[String]) -> usize {
    items.iter().map(String::len).sum()
}

/// Refuses a card with a field past 256 KB, by the field's name.
///
/// # Errors
/// `TooLarge` naming the first such field.
pub fn check(card: &CardInput) -> Result<(), TooLarge> {
    fits(FieldName::Front, card.front.len())?;
    fits(FieldName::Back, card.back.len())?;
    fits(FieldName::Extra, card.extra.len())?;
    fits(FieldName::Choices, list_bytes(&card.choices))?;
    fits(FieldName::Tags, list_bytes(&card.tags))
}

/// Why a card of `kind` with this front can't be studied, if it can't: a
/// picture card needs its picture, and every box on it to be one Kata reads.
/// `was` is the front it had, if it was a picture card already: what was
/// wrong with that is no reason to refuse a change that puts other things right.
#[must_use]
pub fn unasked(kind: CardKind, front: &str, was: Option<&str>) -> Option<String> {
    if kind != CardKind::Picture {
        return None;
    }
    let asks = |p: &Picture<'_>| p.boxes.iter().any(|b| !b.numbers.is_empty());
    let picture = Picture::read(front);
    let was = was.map(Picture::read);
    let old: HashSet<&str> = was.iter().flat_map(|was| &was.broken).copied().collect();
    if let Some(text) = picture.broken.iter().find(|text| !old.contains(*text)) {
        return Some(format!("Kata can't read this box: `{}`.", crate::ops::shown(text)));
    }
    if picture.image.is_none() && was.as_ref().is_none_or(|was| was.image.is_some()) {
        return Some(
            "A picture card's front needs its picture alone on a line: `![name](media/file.png)`.".into(),
        );
    }
    (!asks(&picture) && was.as_ref().is_none_or(asks)).then(|| {
        "A picture card's front needs a box for each part it asks, such as `{{c1::image-occlusion:rect:left=.1:top=.2:width=.3:height=.1:name=Nucleus:oi=1}}` (parts of the picture's width and height).".into()
    })
}

/// The fields `edit` sets, each checked; its deck read by `deck`.
///
/// # Errors
/// `TooLarge` naming a field past 256 KB; whatever `deck` refuses.
pub fn edit_fields<E: From<TooLarge>>(
    edit: CardEdit,
    deck: impl FnOnce(&str) -> Result<DeckId, E>,
) -> Result<Vec<CardField>, E> {
    let mut fields = Vec::new();
    if let Some(name) = edit.deck {
        fields.push(CardField::Deck(deck(&name)?));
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
    if let Some(tags) = edit.tags {
        fits(FieldName::Tags, list_bytes(&tags))?;
        fields.push(CardField::Tags(tags));
    }
    Ok(fields)
}

/// The first tag that isn't one word of 1 to 120 characters (no spaces, no
/// control or direction characters), if any.
#[must_use]
pub fn bad_tag(tags: &[String]) -> Option<&str> {
    tags.iter()
        .find(|t| {
            t.is_empty()
                || t.chars().count() > MAX_NAME_CHARS
                || t.chars().any(|c| c.is_whitespace() || c.is_control() || crate::names::hides(c))
        })
        .map(String::as_str)
}
