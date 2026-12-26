// SPDX-License-Identifier: AGPL-3.0-or-later
//! Cards from a file for `kata add --file`: Markdown notes, a CSV or TSV
//! sheet (its columns guessed, as Import guesses them) or JSON, converted
//! as Import converts them.

use std::collections::HashMap;

use kata_api::{ApiError, CardInput};
use kata_core::model::CardKind;
use kata_import::plan::{self, Again, ImportPlan};
use kata_import::{notes, text};

/// What a file's cards are written in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Notes,
    Csv,
    Tsv,
    Json,
}

impl Format {
    /// By the name given to `--format`.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "md" | "markdown" => Some(Self::Notes),
            "csv" => Some(Self::Csv),
            "tsv" | "txt" | "text" => Some(Self::Tsv),
            "json" => Some(Self::Json),
            _ => None,
        }
    }

    /// By the file's extension.
    #[must_use]
    pub fn of(file: &str) -> Option<Self> {
        let (_, ext) = file.rsplit_once('.')?;
        Self::named(ext)
    }

    /// For standard input given no `--format`: JSON when it starts as a
    /// list, else rows of text.
    #[must_use]
    pub fn guessed(bytes: &[u8]) -> Self {
        if bytes.trim_ascii_start().starts_with(b"[") { Self::Json } else { Self::Tsv }
    }

    const fn extension(self) -> &'static str {
        match self {
            Self::Notes => "md",
            Self::Csv => "csv",
            Self::Tsv => "tsv",
            Self::Json => "json",
        }
    }
}

/// The cards in `bytes`, and how many rows or paragraphs held none.
/// `kind` is the kind for a sheet's rows.
///
/// # Errors
/// `BadInput` for JSON that isn't a list of cards, text that isn't UTF-8
/// Markdown, or a file with images (`kata import` keeps those).
pub fn read(bytes: &[u8], format: Format, kind: CardKind) -> Result<(Vec<CardInput>, u32), ApiError> {
    let name = format!("cards.{}", format.extension());
    let plan = match format {
        Format::Json => {
            let cards: Vec<CardInput> = serde_json::from_slice(bytes).map_err(|e| {
                ApiError::BadInput(format!(
                    "The JSON isn't a list of cards like [{{\"front\": \"...\", \"back\": \"...\"}}]: {e}."
                ))
            })?;
            return Ok((cards, 0));
        }
        Format::Notes => {
            let markdown = std::str::from_utf8(bytes)
                .map_err(|_| ApiError::BadInput("The Markdown isn't UTF-8 text.".into()))?;
            plan::build_notes(&notes::read(markdown, &name), &HashMap::new(), Again::Update)
        }
        Format::Csv | Format::Tsv => {
            let source = text::read(bytes, &name);
            let roles = text::guess_roles(&source.rows, source.header);
            plan::build_text(&source, &roles, kind, &HashMap::new(), Again::Update)
        }
    };
    cards_of(plan)
}

fn cards_of(plan: ImportPlan) -> Result<(Vec<CardInput>, u32), ApiError> {
    if plan.cards.iter().any(|c| !c.images.is_empty() || !c.inline.is_empty()) {
        return Err(ApiError::BadInput(
            "These cards have images, which `kata add` can't carry; `kata import` keeps them.".into(),
        ));
    }
    let skipped = plan.skipped.iter().map(|(_, n)| n).sum();
    let cards = plan
        .cards
        .into_iter()
        .map(|c| {
            let new = c.card.new;
            CardInput {
                kind: new.kind,
                front: new.front,
                back: new.back,
                extra: new.extra,
                choices: Vec::new(),
                tags: new.tags,
            }
        })
        .collect();
    Ok((cards, skipped))
}
