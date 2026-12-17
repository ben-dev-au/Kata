// SPDX-License-Identifier: AGPL-3.0-or-later
//! Each operation, written once: every door's requests end here.

use kata_core::event::{CardField, DraftNote, EntityRef, Suggestion};
use std::collections::HashSet;

use kata_core::ids::{ApiTable, CardId, CollectionId, DeckId, api_id};
use kata_core::model::NewCard;
use kata_core::settings::Arrival;
use kata_core::store::{
    BrowseQuery, CardDetail, ImageKind, Library, MAX_PAGE, MAX_SEARCH_CHARS, MEDIA_BYTES,
};

use crate::backend::{Caller, Hint};
use crate::checks::{self, CardEdit, CardInput, FieldName, MAX_CARDS, MAX_IDS};
use crate::names::{NameProblem, checked_name};
use crate::request::{ApiError, CardLine, CardView, DeckLine, DraftFrom, Request, Response};
use crate::search;
use crate::tree::{Tree, parts};

/// A page of matches when none is asked for.
const PAGE: u32 = 50;

/// The longest piece of what was sent that a refusal repeats, in characters.
const SHOWN_CHARS: usize = 40;

/// Answers `request` from `caller` on `library`: the one place each
/// operation is written.
///
/// # Errors
/// The request refused, in words for the caller: what was wrong, and what
/// to do.
pub fn run(library: &mut Library, caller: &Caller, request: Request) -> Result<Response, ApiError> {
    match request {
        Request::Decks => decks(library),
        Request::CreateDeck { path } => create_deck(library, &path),
        Request::Find { query, after, limit } => find(library, query, after.as_deref(), limit),
        Request::Card { id } => card(library, caller, &id),
        Request::AddCards { deck, cards, draft } => add_cards(library, caller, &deck, cards, draft),
        Request::EditCard { id, edit, suggest } => edit_card(library, caller, &id, edit, suggest),
        Request::AddMedia { name, bytes } => add_media(library, &name, &bytes),
        Request::Import { path, how } => crate::import::import(library, &path, how.unwrap_or_default()),
        Request::Keep { ids } => Ok(Response::Counts(library.keep_drafts(&card_ids(caller, &ids)?)?)),
        Request::Discard { ids } => Ok(Response::Counts(library.discard_drafts(&card_ids(caller, &ids)?)?)),
        Request::DeleteCards { ids } => {
            library.delete_cards(&live_cards(library, caller, &ids)?)?;
            Ok(Response::Done)
        }
        Request::SetTags { ids, add, remove } => set_tags(library, caller, &ids, &add, &remove),
        Request::MoveCards { ids, deck } => {
            let ids = live_cards(library, caller, &ids)?;
            let deck = deck_named(library, caller, &deck)?;
            library.edit_cards(ids.into_iter().map(|id| (id, vec![CardField::Deck(deck)])).collect())?;
            Ok(Response::Done)
        }
        Request::Tags => Ok(Response::Tags(library.tags()?)),
        Request::Duplicates { fronts, deck, children } => {
            if fronts.len() > MAX_IDS {
                return Err(too_many());
            }
            let deck = deck.map(|d| deck_named(library, caller, &d)).transpose()?;
            let known = library.fronts(deck, children)?;
            Ok(Response::Flags(fronts.iter().map(|f| known.contains(f)).collect()))
        }
        Request::Browse { .. } => {
            Err(ApiError::Unsupported("Browse opens in Kata's window, and Kata isn't open.".into()))
        }
        Request::FindIds { query } => find_ids(library, &query),
        Request::CardsByApiId { ids } => cards_by_api_id(library, &ids),
    }
}

/// The numbers of the cards `query` finds, each once, in the order added.
fn find_ids(lib: &Library, query: &str) -> Result<Response, ApiError> {
    let condition = search::parse(query)?.to_match(&Tree::read(lib)?);
    let mut seen = HashSet::new();
    let ids = lib.match_cards(&condition)?.into_iter().map(|(_, n)| n).filter(|&n| seen.insert(n)).collect();
    Ok(Response::ApiIds(ids))
}

fn cards_by_api_id(lib: &Library, ids: &[i64]) -> Result<Response, ApiError> {
    if ids.len() > MAX_IDS {
        return Err(too_many());
    }
    let tree = Tree::read(lib)?;
    let mut views = Vec::with_capacity(ids.len());
    for &n in ids {
        for id in lib.by_api_id(ApiTable::Cards, n)? {
            if let Some(card) = lib.card(CardId::from_uuid(id))? {
                views.push(view(card, &tree));
            }
        }
    }
    Ok(Response::Cards(views))
}

/// `text` as a refusal repeats it: control characters dropped, cut short.
fn shown(text: &str) -> String {
    let clean: String = text.chars().filter(|c| !c.is_control()).collect();
    if clean.chars().count() > SHOWN_CHARS {
        let cut: String = clean.chars().take(SHOWN_CHARS).collect();
        format!("{cut}…")
    } else {
        clean
    }
}

fn too_many() -> ApiError {
    ApiError::BadInput(format!("At most {} cards in one request; send the rest in another.", group(MAX_IDS)))
}

/// `n` with a comma between thousands.
fn group(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn gone(caller: &Caller, id: &str) -> ApiError {
    ApiError::NotFound(format!(
        "No card has the id `{}`: it was deleted, or never was. {}",
        shown(id),
        caller.hint(Hint::FindIds)
    ))
}

/// A card id as sent.
fn card_id(caller: &Caller, id: &str) -> Result<CardId, ApiError> {
    id.trim().parse().map_err(|_| {
        ApiError::BadInput(format!("`{}` isn't a card id. {}", shown(id), caller.hint(Hint::FindIds)))
    })
}

/// The ids sent, each one an id; at most [`MAX_IDS`].
fn card_ids(caller: &Caller, ids: &[String]) -> Result<Vec<CardId>, ApiError> {
    if ids.len() > MAX_IDS {
        return Err(too_many());
    }
    ids.iter().map(|id| card_id(caller, id)).collect()
}

/// The ids sent, each a live card.
fn live_cards(lib: &Library, caller: &Caller, ids: &[String]) -> Result<Vec<CardId>, ApiError> {
    let parsed = card_ids(caller, ids)?;
    for (id, sent) in parsed.iter().zip(ids) {
        if !lib.is_live(EntityRef::Card(*id))? {
            return Err(gone(caller, sent));
        }
    }
    Ok(parsed)
}

/// The deck `deck` names: its id, or its path.
fn deck_in(tree: &Tree, caller: &Caller, deck: &str) -> Result<DeckId, ApiError> {
    if let Ok(id) = deck.trim().parse::<DeckId>()
        && tree.has(id)
    {
        return Ok(id);
    }
    tree.find(deck).ok_or_else(|| {
        ApiError::NotFound(format!("No deck is named `{}`. {}", shown(deck), caller.hint(Hint::ListDecks)))
    })
}

fn deck_named(lib: &Library, caller: &Caller, deck: &str) -> Result<DeckId, ApiError> {
    deck_in(&Tree::read(lib)?, caller, deck)
}

fn decks(lib: &Library) -> Result<Response, ApiError> {
    let tree = Tree::read(lib)?;
    Ok(Response::Decks(
        tree.decks
            .iter()
            .map(|d| DeckLine {
                id: d.id.to_string(),
                path: tree.path(d.id),
                cards: d.total,
                due: d.due,
                api_id: api_id(&d.id.as_uuid()),
            })
            .collect(),
    ))
}

/// Why a part of a deck's path can't be a name.
fn bad_part(path: &str, part: &str, problem: NameProblem) -> ApiError {
    ApiError::BadInput(match problem {
        NameProblem::Empty => {
            format!("Each part of a deck's path needs a name: `{}` has an empty one.", shown(path))
        }
        NameProblem::Long => format!(
            "Each part of a deck's path is at most {} characters: `{}` is longer.",
            crate::names::MAX_NAME_CHARS,
            shown(part)
        ),
        NameProblem::Control => format!(
            "A deck's name can't hold tabs, line breaks or characters that reorder text: `{}` does.",
            shown(part)
        ),
    })
}

fn create_deck(lib: &mut Library, path: &str) -> Result<Response, ApiError> {
    let names = parts(path)
        .into_iter()
        .map(|part| checked_name(part).map_err(|p| bad_part(path, part, p)))
        .collect::<Result<Vec<String>, ApiError>>()?;
    let tree = Tree::read(lib)?;
    // A first part naming a collection puts the decks in it.
    let collection: Option<CollectionId> =
        if names.len() > 1 { names.first().and_then(|n| tree.collection(n)) } else { None };
    let names = &names[usize::from(collection.is_some())..];
    let mut parent: Option<DeckId> = None;
    let mut made = None;
    for name in names {
        if let Some(found) = tree.child(parent, collection, name).filter(|_| made.is_none()) {
            parent = Some(found);
            continue;
        }
        let id = lib.create_deck(name, collection)?;
        if parent.is_some() {
            lib.move_deck(id, parent, collection)?;
        }
        parent = Some(id);
        made = Some(id);
    }
    match (made, parent) {
        (Some(id), _) => Ok(Response::Ids(vec![id.to_string()])),
        (None, Some(id)) => Err(ApiError::BadInput(format!(
            "A deck named `{}` is already there; use it, or choose another name.",
            tree.path(id)
        ))),
        (None, None) => Err(ApiError::BadInput("A deck's path needs a name after the collection's.".into())),
    }
}

fn find(lib: &Library, query: String, after: Option<&str>, limit: Option<u32>) -> Result<Response, ApiError> {
    if query.chars().count() > MAX_SEARCH_CHARS {
        return Err(ApiError::BadInput(format!("A search is at most {MAX_SEARCH_CHARS} characters.")));
    }
    let limit = limit.unwrap_or(PAGE);
    if !(1..=MAX_PAGE).contains(&limit) {
        return Err(ApiError::BadInput(format!("A page holds 1 to {MAX_PAGE} cards.")));
    }
    let index: u32 = match after {
        None => 0,
        Some(after) => after.parse().map_err(|_| {
            ApiError::BadInput("`after` takes what the page before gave; search again without it.".into())
        })?,
    };
    let page = lib.browse_at(&BrowseQuery { text: query, ..BrowseQuery::default() }, index, limit)?;
    let tree = Tree::read(lib)?;
    let shown = u32::try_from(page.rows.len()).unwrap_or(u32::MAX);
    let left = page.total.unwrap_or(0).saturating_sub(index.saturating_add(shown));
    Ok(Response::Page {
        cards: page
            .rows
            .into_iter()
            .map(|r| CardLine {
                id: r.id.to_string(),
                deck_path: tree.path(r.deck),
                kind: r.kind,
                front: r.front,
                state: r.state,
                draft: r.draft.is_some(),
            })
            .collect(),
        after: (left > 0).then(|| (index + shown).to_string()),
        left,
    })
}

fn card(lib: &Library, caller: &Caller, id: &str) -> Result<Response, ApiError> {
    let card = lib.card(card_id(caller, id)?)?.ok_or_else(|| gone(caller, id))?;
    Ok(Response::Card(Box::new(view(card, &Tree::read(lib)?))))
}

fn view(card: CardDetail, tree: &Tree) -> CardView {
    CardView {
        id: card.id.to_string(),
        api_id: api_id(&card.id.as_uuid()),
        deck: card.deck.to_string(),
        deck_path: tree.path(card.deck),
        kind: card.kind,
        front: card.front,
        back: card.back,
        extra: card.extra,
        tags: card.tags,
        suspended: card.suspended,
        choices: card.choices,
        front_html: card.front_html,
        back_html: card.back_html,
        extra_html: card.extra_html,
        draft: card.draft,
        suggestion: card.suggestion,
    }
}

fn check_tags(tags: &[String]) -> Result<(), ApiError> {
    match checks::bad_tag(tags) {
        Some(tag) => Err(ApiError::BadInput(format!(
            "A tag is one word of at most {} characters: `{}` isn't.",
            crate::names::MAX_NAME_CHARS,
            shown(tag)
        ))),
        None => Ok(()),
    }
}

/// Who wrote a draft or change from `caller`, with where it came from.
fn note(caller: &Caller, from: Option<DraftFrom>) -> Result<DraftNote, ApiError> {
    let from = from.unwrap_or_default();
    let note = DraftNote { by: caller.by(), source: from.source, passage: from.passage };
    if note.fits() {
        Ok(note)
    } else {
        Err(ApiError::BadInput(
            "A source is at most 300 characters and a passage at most 4,000; shorten them.".into(),
        ))
    }
}

fn add_cards(
    lib: &mut Library,
    caller: &Caller,
    deck: &str,
    cards: Vec<CardInput>,
    draft: Option<DraftFrom>,
) -> Result<Response, ApiError> {
    if cards.len() > MAX_CARDS {
        return Err(ApiError::BadInput(format!(
            "At most {} cards in one request; send the rest in another.",
            group(MAX_CARDS)
        )));
    }
    let deck = deck_named(lib, caller, deck)?;
    for card in &cards {
        checks::check(card)?;
        check_tags(&card.tags)?;
    }
    // The person's own cards go straight in unless they ask otherwise.
    let as_draft =
        draft.is_some() && matches!(caller, Caller::Cli) || caller.arrival(lib)? == Arrival::Drafts;
    let note = if as_draft { Some(note(caller, draft)?) } else { None };
    let cards = cards
        .into_iter()
        .map(|c| {
            (NewCard { kind: c.kind, front: c.front, back: c.back, extra: c.extra, tags: c.tags }, c.choices)
        })
        .collect();
    let ids = lib.add_cards_as(deck, cards, note.as_ref())?;
    Ok(Response::Ids(ids.into_iter().map(|id| id.to_string()).collect()))
}

fn edit_card(
    lib: &mut Library,
    caller: &Caller,
    id: &str,
    edit: CardEdit,
    suggest: Option<DraftFrom>,
) -> Result<Response, ApiError> {
    let card = card_id(caller, id)?;
    if !lib.is_live(EntityRef::Card(card))? {
        return Err(gone(caller, id));
    }
    if let Some(tags) = &edit.tags {
        check_tags(tags)?;
    }
    let as_suggestion =
        suggest.is_some() && matches!(caller, Caller::Cli) || caller.arrival(lib)? == Arrival::Drafts;
    if as_suggestion {
        let CardEdit { deck: None, kind: None, choices: None, nice: None, front, back, extra, tags } = edit
        else {
            return Err(ApiError::BadInput(
                "An assistant's change can set the front, back, extra and tags; the deck, kind, choices and nice-to-learn mark are changed in Kata.".into(),
            ));
        };
        if front.is_none() && back.is_none() && extra.is_none() && tags.is_none() {
            return Err(ApiError::BadInput("The change sets nothing; send the fields it changes.".into()));
        }
        for (field, text) in
            [(FieldName::Front, &front), (FieldName::Back, &back), (FieldName::Extra, &extra)]
        {
            checks::fits(field, text.as_ref().map_or(0, String::len))?;
        }
        checks::fits(FieldName::Tags, tags.as_deref().map_or(0, checks::list_bytes))?;
        let note = note(caller, suggest)?;
        lib.suggest(card, Suggestion { front, back, extra, tags, note })?;
        return Ok(Response::Done);
    }
    let tree = Tree::read(lib)?;
    let fields = checks::edit_fields(edit, |deck| deck_in(&tree, caller, deck))?;
    lib.edit_card(card, fields)?;
    Ok(Response::Done)
}

fn add_media(lib: &mut Library, name: &str, bytes: &[u8]) -> Result<Response, ApiError> {
    if ImageKind::of(bytes).is_none() {
        return Err(ApiError::BadInput(format!(
            "Kata keeps PNG, JPEG, GIF and WebP images; `{}` is none of these.",
            shown(name)
        )));
    }
    if bytes.len() > MEDIA_BYTES {
        return Err(ApiError::TooLarge { field: FieldName::Image });
    }
    Ok(Response::Media { link: lib.add_media(bytes)? })
}

fn set_tags(
    lib: &mut Library,
    caller: &Caller,
    ids: &[String],
    add: &[String],
    remove: &[String],
) -> Result<Response, ApiError> {
    check_tags(add)?;
    let ids = live_cards(lib, caller, ids)?;
    let mut edits = Vec::with_capacity(ids.len());
    for id in ids {
        let Some(card) = lib.card(id)? else { return Err(gone(caller, &id.to_string())) };
        let mut tags: Vec<String> = card.tags.into_iter().filter(|t| !remove.contains(t)).collect();
        for tag in add {
            if !tags.contains(tag) {
                tags.push(tag.clone());
            }
        }
        checks::fits(FieldName::Tags, checks::list_bytes(&tags))?;
        edits.push((id, vec![CardField::Tags(tags)]));
    }
    lib.edit_cards(edits)?;
    Ok(Response::Done)
}
