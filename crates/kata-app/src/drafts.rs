// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Drafts list in Browse: cards an assistant or another app wrote, and
//! changes they suggested, each shown with who wrote it and what from, and
//! kept or discarded by id.

use std::collections::HashMap;
use std::hash::BuildHasher;

use kata_core::event::DraftNote;
use kata_core::ids::{CardId, DeckId};
use kata_core::model::CardKind;
use kata_core::store::{BrowseQuery, DraftCounts, KeepCounts, Library, MAX_PAGE, waiting_mark};
use serde::Serialize;

use crate::commands::{CommandError, card_id};

/// The most cards one `draft_cards` shows.
pub const MOST_SHOWN: usize = 100;

/// A suggested change: the fields it sets, as safe HTML, and who wrote it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SuggestionView {
    pub front_html: Option<String>,
    pub back_html: Option<String>,
    pub extra_html: Option<String>,
    pub tags: Option<Vec<String>>,
    pub note: DraftNote,
}

/// A card waiting in Drafts: a draft, or a card with a suggested change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftCard {
    pub id: CardId,
    pub deck: DeckId,
    pub kind: CardKind,
    pub front_html: String,
    pub back_html: String,
    pub extra_html: String,
    /// A multiple-choice card's other choices, as Keep keeps them.
    pub choices_html: Vec<String>,
    pub tags: Vec<String>,
    /// Which content this is: Keep and Discard given it leave the card
    /// waiting if it has changed since.
    pub version: String,
    /// Who wrote it, while it is a draft.
    pub draft: Option<DraftNote>,
    pub suggestion: Option<SuggestionView>,
}

/// How many drafts and suggested changes wait.
///
/// # Errors
/// The library's own errors.
pub fn draft_counts(lib: &Library) -> Result<DraftCounts, CommandError> {
    Ok(lib.drafts()?)
}

/// Every draft and card with a suggested change, in Browse's order.
///
/// # Errors
/// The library's own errors.
pub fn draft_ids(lib: &Library) -> Result<Vec<String>, CommandError> {
    let query = BrowseQuery { drafts: true, ..BrowseQuery::default() };
    let mut ids = Vec::new();
    let mut after = None;
    loop {
        let page = lib.browse(&query, after.as_deref(), MAX_PAGE)?;
        ids.extend(page.rows.iter().map(|r| r.id.to_string()));
        match page.next {
            Some(next) => after = Some(next),
            None => return Ok(ids),
        }
    }
}

/// The cards `ids` names that still wait, as the list shows them; at most
/// [`MOST_SHOWN`].
///
/// # Errors
/// `BadId` for an id that isn't one; `BadInput` for too many.
pub fn draft_cards(lib: &Library, ids: &[String]) -> Result<Vec<DraftCard>, CommandError> {
    if ids.len() > MOST_SHOWN {
        return Err(CommandError::BadInput { message: format!("at most {MOST_SHOWN} drafts at once") });
    }
    let mut shown = Vec::with_capacity(ids.len());
    for id in ids {
        let id = card_id(id)?;
        let Some(card) = lib.card(id)? else { continue };
        if card.draft.is_none() && card.suggestion.is_none() {
            continue;
        }
        // Marked from this very read, so Keep and Discard take only what showed.
        let version = waiting_mark(&card)?;
        let suggestion = card.suggestion.map(|s| {
            // Rendered as the card would be with the change kept.
            let after = lib.preview_card(
                card.kind,
                s.front.as_deref().unwrap_or(&card.front),
                s.back.as_deref().unwrap_or(&card.back),
                s.extra.as_deref().unwrap_or(&card.extra),
                &card.choices,
            );
            SuggestionView {
                front_html: s.front.map(|_| after.front),
                back_html: s.back.map(|_| after.back),
                extra_html: s.extra.map(|_| after.extra),
                tags: s.tags,
                note: s.note,
            }
        });
        shown.push(DraftCard {
            id: card.id,
            deck: card.deck,
            kind: card.kind,
            front_html: card.front_html,
            back_html: card.back_html,
            extra_html: card.extra_html,
            choices_html: card.choices_html,
            tags: card.tags,
            version,
            draft: card.draft,
            suggestion,
        });
    }
    Ok(shown)
}

fn parsed(ids: &[String]) -> Result<Vec<CardId>, CommandError> {
    ids.iter().map(|id| card_id(id)).collect()
}

fn versions<S: BuildHasher>(
    shown: &HashMap<String, String, S>,
) -> Result<HashMap<CardId, String>, CommandError> {
    shown.iter().map(|(id, version)| Ok((card_id(id)?, version.clone()))).collect()
}

/// Keeps the drafts and suggested changes `ids` names, but not one whose
/// version `shown` gives and which has changed since.
///
/// # Errors
/// `BadId`; the library's own errors.
pub fn keep_cards<S: BuildHasher>(
    lib: &mut Library,
    ids: &[String],
    shown: &HashMap<String, String, S>,
) -> Result<KeepCounts, CommandError> {
    Ok(lib.keep_drafts_seen(&parsed(ids)?, &versions(shown)?)?)
}

/// Discards the drafts (to Recently deleted) and suggested changes `ids`
/// names, but not one that changed since `shown`'s version of it.
///
/// # Errors
/// `BadId`; the library's own errors.
pub fn discard_cards<S: BuildHasher>(
    lib: &mut Library,
    ids: &[String],
    shown: &HashMap<String, String, S>,
) -> Result<KeepCounts, CommandError> {
    Ok(lib.discard_drafts_seen(&parsed(ids)?, &versions(shown)?)?)
}
