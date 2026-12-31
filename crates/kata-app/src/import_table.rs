// SPDX-License-Identifier: AGPL-3.0-or-later
//! The import's table as the page sends and is sent it: what was chosen on
//! a row, a deck's row, a page of cards, and one card as it will come in.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, PoisonError};

use kata_core::ids::{CardId, CollectionId};
use kata_core::model::CardKind;
use kata_core::store::{CardDetail, ImportCollection, SourceState, free_name};
use kata_import::MediaEntry;
use kata_import::apply::LibraryAccess;
use kata_import::file::Source;
use kata_import::plan::{
    self, Added, AskingCard, CardState, Cell, Choices, DeckRow, Held, ImportPlan, Index, Preview, ROW_TAGS,
    RowAsks, RowChoice, RowTag, Settling, Side, SkipWhy, TableCard, TagChoice, TextAs, Tick,
};
use kata_import::text::Role;
use serde::{Deserialize, Serialize};

use crate::commands::CommandError;
use crate::import_check::CheckView;
use crate::import_view::SkipView;

/// The most cards one page of the table holds.
pub const MAX_CARDS: usize = 200;

/// Two enums, one on the wire and one in the planner, that name the same things.
macro_rules! mirror {
    ($(#[$doc:meta])* $view:ident, $plan:ty, $($name:ident),+) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "camelCase")]
        pub enum $view { $($name),+ }

        impl From<$plan> for $view {
            fn from(value: $plan) -> $view {
                match value { $(<$plan>::$name => $view::$name),+ }
            }
        }

        impl From<$view> for $plan {
            fn from(value: $view) -> $plan {
                match value { $($view::$name => <$plan>::$name),+ }
            }
        }
    };
}

mirror!(
    /// Where a source field goes.
    FieldSide,
    Side,
    Front,
    Back,
    Extra,
    Picture,
    Tags,
    Out
);
mirror!(
    /// What a source field holds.
    HeldView,
    Held,
    Nothing,
    Words,
    Cloze
);

mirror!(
    /// How a card's fields are read.
    TextView,
    TextAs,
    Markdown,
    Plain
);
mirror!(
    /// What a row says of a tag.
    TagOption,
    TagChoice,
    Add,
    Keep,
    Out
);
mirror!(
    /// Whether a row's cards come in, or have a tag.
    TickView,
    Tick,
    On,
    Off,
    Some
);
mirror!(
    /// Where a tag was added: on the row itself, or on one above it.
    AddedView,
    Added,
    Here,
    Above
);

impl From<Role> for FieldSide {
    fn from(role: Role) -> FieldSide {
        match role {
            Role::Front => FieldSide::Front,
            Role::Back => FieldSide::Back,
            Role::Extra => FieldSide::Extra,
            Role::Tags => FieldSide::Tags,
            Role::Skip => FieldSide::Out,
        }
    }
}

/// Where to import into: a collection already here by its id, a new one, or
/// none.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum IntoOption {
    Id(CollectionId),
    Name(String),
    Nowhere,
}

/// What was chosen on a row.
#[derive(Debug, Default, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RowOptions {
    pub include: Option<bool>,
    pub collection: Option<IntoOption>,
    pub kind: Option<CardKind>,
    pub text: Option<TextView>,
    #[serde(default)]
    pub tags: BTreeMap<String, TagOption>,
}

impl RowOptions {
    /// As the planner takes it. `here` holds the library's collections by
    /// name: one gone since it was chosen is no choice, and a new one takes
    /// a name none of them has.
    pub(crate) fn choice(&self, here: &HashMap<CollectionId, String>) -> RowChoice {
        let taken = |name: &str| here.values().any(|n| n == name);
        RowChoice {
            include: self.include,
            collection: self.collection.as_ref().and_then(|into| match into {
                IntoOption::Id(id) => here.contains_key(id).then_some(ImportCollection::Existing(*id)),
                IntoOption::Name(name) => {
                    let name = name.trim();
                    (!name.is_empty()).then(|| ImportCollection::New(free_name(name, taken)))
                }
                IntoOption::Nowhere => Some(ImportCollection::Nowhere),
            }),
            kind: self.kind,
            text: self.text.map(TextAs::from),
            tags: self.tags.iter().map(|(tag, choice)| (tag.clone(), (*choice).into())).collect(),
        }
    }
}

/// A value a row shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CellView<T> {
    /// None when the cards inside hold more than one.
    pub value: Option<T>,
    /// Chosen on this row.
    pub set: bool,
    /// Rows inside it that chose something else.
    pub differ: u32,
}

impl<T> CellView<T> {
    fn of<P: Copy>(cell: &Cell<P>, to: impl Fn(P) -> T) -> Self {
        CellView { value: cell.value.map(to), set: cell.set, differ: cell.differ }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagView {
    pub name: String,
    pub cards: u32,
    pub tick: TickView,
    pub added: Option<AddedView>,
}

impl From<&RowTag> for TagView {
    fn from(tag: &RowTag) -> TagView {
        TagView {
            name: tag.name.clone(),
            cards: tag.cards,
            tick: tag.tick.into(),
            added: tag.added.map(AddedView::from),
        }
    }
}

/// The cards of one source type in a deck.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RowTypeView {
    /// As `TypeView::id`.
    pub id: String,
    pub cards: u32,
    /// Those in no deck inside it.
    pub own: u32,
}

/// Cards of one type that lack the same, left out together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeftView {
    pub r#type: String,
    pub why: SkipView,
}

/// The cards still to settle in a deck and the decks inside it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RowAsksView {
    pub cards: u32,
    /// The deck's own come before those inside it.
    pub first: AskingCardView,
}

/// A card still to settle, and what it lacks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AskingCardView {
    pub key: String,
    /// The deck it is in.
    pub path: Vec<String>,
    /// As `TypeView::id`; empty for text.
    pub r#type: String,
    pub why: SkipView,
}

impl From<&RowAsks> for RowAsksView {
    fn from(asks: &RowAsks) -> RowAsksView {
        let AskingCard { key, path, type_id, why } = asks.first.clone();
        RowAsksView {
            cards: asks.cards,
            first: AskingCardView { key, path, r#type: type_id, why: why.into() },
        }
    }
}

/// A deck's row; the first, with an empty path, is everything's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeckRowView {
    pub path: Vec<String>,
    pub total: u32,
    pub cards: u32,
    pub own: u32,
    /// Those not here yet, which go to its collection.
    pub fresh: u32,
    /// Those here already that this import doesn't write.
    pub stays: u32,
    /// Those that take the type, text and tags chosen.
    pub takes: u32,
    pub tick: TickView,
    pub collection: CellView<usize>,
    pub kind: CellView<CardKind>,
    pub text: Option<CellView<TextView>>,
    /// The source types of its cards.
    pub types: Vec<RowTypeView>,
    /// The groups of cards lacking the same that were left out together
    /// and have cards inside.
    pub left: Vec<LeftView>,
    /// Its cards still to settle; none when there are none.
    pub asks: Option<RowAsksView>,
    pub tags: Vec<TagView>,
    pub tag_count: u32,
}

impl From<&DeckRow> for DeckRowView {
    fn from(row: &DeckRow) -> DeckRowView {
        DeckRowView {
            path: row.path.clone(),
            total: row.total,
            cards: row.cards,
            own: row.own,
            fresh: row.fresh,
            stays: row.stays,
            takes: row.takes,
            tick: row.tick.into(),
            collection: CellView::of(&row.collection, |c| c),
            kind: CellView::of(&row.kind, |k| k),
            text: row.text.as_ref().map(|text| CellView::of(text, TextView::from)),
            types: row
                .types
                .iter()
                .map(|t| RowTypeView { id: t.id.clone(), cards: t.cards, own: t.own })
                .collect(),
            left: row
                .left
                .iter()
                .map(|(id, why)| LeftView { r#type: id.clone(), why: (*why).into() })
                .collect(),
            asks: row.asks.as_ref().map(RowAsksView::from),
            tags: row.tags.iter().map(TagView::from).collect(),
            tag_count: row.tag_count,
        }
    }
}

/// How a card in the file stands to the library.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StateView {
    New,
    Changed,
    Same,
    Deleted,
    Skipped,
}

/// One card's row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardRowView {
    /// What its choices are sent by.
    pub key: String,
    /// The first line of its front, its clozes blanked.
    pub front: String,
    pub kind: CardKind,
    pub text: Option<TextView>,
    pub included: bool,
    /// Whether it takes what's chosen; one that doesn't stays as it is here.
    pub takes: bool,
    pub state: StateView,
    /// Why it can't come in, for one skipped.
    pub why: Option<SkipView>,
    /// Its source type, as `TypeView::id`; empty for text.
    pub r#type: String,
    /// What it lacks, or did until it was settled.
    pub check: Option<CheckView>,
    pub tags: Vec<TagView>,
    pub tag_count: u32,
}

/// One card as it will come in, or, for one this import leaves, as it is here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardAsView {
    pub kind: CardKind,
    pub front: String,
    pub back: String,
    pub extra: String,
    pub choices: Vec<String>,
    pub tags: Vec<String>,
    /// The images it links that can't be shown until it's imported.
    pub images: u32,
    /// What it still lacks to come in.
    pub lacks: Option<SkipView>,
}

/// A card to show, and the pictures it names.
pub(crate) struct Shown {
    pub card: CardAsView,
    /// The file's images its fields link, by name.
    pub images: Vec<String>,
    /// Images written into its fields, linked as `inline:<n>`.
    pub inline: Vec<Vec<u8>>,
}

/// A file read, to plan from and to read its cards again one at a time.
pub(crate) struct Reading {
    pub source: Source,
    index: Option<Index>,
    settling: Settling,
    /// What each field holds, by the note's place, for those looked at.
    held: Mutex<HashMap<usize, Vec<Held>>>,
}

impl Reading {
    pub fn new(source: Source) -> Reading {
        let index = match &source {
            Source::Package(package) => Some(Index::new(package)),
            Source::Text(_) | Source::Notes(_) => None,
        };
        Reading { source, index, settling: Settling::default(), held: Mutex::default() }
    }

    /// Settles a package by the cards here, `known`, before it's planned;
    /// whether that changed it, so a plan made before isn't of it any more.
    #[must_use]
    pub fn settle(&mut self, known: &HashMap<String, SourceState>) -> bool {
        if let Source::Package(package) = &mut self.source
            && self.settling.settle(package, known)
        {
            self.index = Some(Index::new(package));
            self.held = Mutex::default();
            return true;
        }
        false
    }

    /// What each field of the notes at `notes` holds, in their order.
    /// Whatever is chosen, they hold the same: each is read once.
    pub(crate) fn held(&self, notes: &[usize]) -> Vec<Vec<Held>> {
        let mut known = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        let new: Vec<usize> = notes.iter().copied().filter(|note| !known.contains_key(note)).collect();
        let read = match (&self.source, self.index()) {
            (Source::Package(package), Some(index)) => plan::notes_held(package, index, &new),
            _ => new.iter().map(|&at| self.fields(at).iter().map(|field| field.held).collect()).collect(),
        };
        known.extend(new.into_iter().zip(read));
        notes.iter().map(|note| known[note].clone()).collect()
    }

    /// The package's picture `name`, as the package lists it.
    pub fn picture(&self, name: &str) -> Option<MediaEntry> {
        match &self.source {
            Source::Package(package) => package.media.get(name).cloned(),
            Source::Text(_) | Source::Notes(_) => None,
        }
    }

    /// A package's lookups, made anew only when settling changed it.
    pub fn index(&self) -> Option<&Index> {
        self.index.as_ref()
    }

    /// `card` as `choices` and, for text, `roles` make it.
    fn card(&self, roles: &[Role], choices: &Choices, card: &TableCard) -> Result<Preview, SkipWhy> {
        let TableCard { note, key, .. } = card;
        let note = *note;
        match (&self.source, &self.index) {
            (Source::Package(package), Some(index)) => plan::preview(package, index, choices, note),
            (Source::Text(text), _) => plan::preview_text(text, roles, CardKind::Basic, choices, note, key),
            (Source::Notes(notes), _) => plan::preview_notes(notes, choices, note, key),
            (Source::Package(_), None) => Err(SkipWhy::NoCards),
        }
    }

    /// What the row of `card` shows, whether it can come in or not.
    pub(crate) fn line(&self, roles: &[Role], choices: &Choices, card: &TableCard) -> String {
        if let Ok(made) = self.card(roles, choices, card) {
            let line = plan::front_line(made.new.kind, &made.new.front);
            // One with nothing on its front is told by what else it has.
            if !line.is_empty() || made.lacks != Some(SkipWhy::EmptyFront) {
                return line;
            }
        }
        let note = card.note;
        match &self.source {
            Source::Package(package) => package.notes.get(note).map(plan::note_line),
            Source::Text(text) => text
                .rows
                .get(note + usize::from(text.header))
                .and_then(|row| row.iter().find(|c| !c.is_empty()).cloned()),
            Source::Notes(notes) => {
                notes.cards.get(note).map(|card| plan::front_line(CardKind::Cloze, &card.front))
            }
        }
        .unwrap_or_default()
    }

    /// The cards of the deck at `path` itself, from the `from`th, `count` of
    /// them at most.
    ///
    /// # Errors
    /// When the library can't be read for those it keeps.
    pub fn cards<L: LibraryAccess>(
        &self,
        planned: &Planned,
        path: &[String],
        from: usize,
        count: usize,
        library: &L,
    ) -> Result<Vec<CardRowView>, CommandError> {
        let cards = planned.plan.table.cards(path).iter().skip(from).take(count.min(MAX_CARDS));
        let mut kept = kept(cards.clone(), library)?;
        Ok(cards
            .map(|card| {
                let mut tags = planned.plan.table.card_tags(&planned.choices, path, card);
                tags.retain(|t| t.tick != Tick::Off);
                let (state, why) = match card.state {
                    CardState::New => (StateView::New, None),
                    CardState::Changed => (StateView::Changed, None),
                    CardState::Same => (StateView::Same, None),
                    CardState::Deleted => (StateView::Deleted, None),
                    CardState::Skipped(why) => (StateView::Skipped, Some(why.into())),
                };
                CardRowView {
                    key: card.key.clone(),
                    front: match card.kept().and_then(|id| kept.remove(&id)) {
                        Some(here) => plan::front_line(here.kind, &here.front),
                        None => self.line(&planned.roles, &planned.choices, card),
                    },
                    kind: card.kind,
                    text: card.text.map(TextView::from),
                    included: card.included,
                    takes: card.takes,
                    state,
                    why,
                    r#type: card.type_id(),
                    check: card.check.map(CheckView::from),
                    tag_count: u32::try_from(tags.len()).unwrap_or(u32::MAX),
                    tags: tags.iter().take(ROW_TAGS).map(TagView::from).collect(),
                }
            })
            .collect())
    }

    /// The card with `key` in the deck at `path` as it will come in, or as
    /// it is here when this import leaves it; none when there is no such
    /// card, or it can't be made into one.
    ///
    /// # Errors
    /// When the library can't be read for one it keeps.
    pub fn preview<L: LibraryAccess>(
        &self,
        planned: &Planned,
        path: &[String],
        key: &str,
        library: &L,
    ) -> Result<Option<Shown>, CommandError> {
        let Some(row) = planned.plan.table.card(path, key) else { return Ok(None) };
        if let Some(here) = kept([row], library)?.into_values().next() {
            let card = CardAsView {
                kind: here.kind,
                front: here.front,
                back: here.back,
                extra: here.extra,
                choices: here.choices,
                tags: here.tags,
                images: 0,
                lacks: None,
            };
            return Ok(Some(Shown { card, images: Vec::new(), inline: Vec::new() }));
        }
        let card = self.card(&planned.roles, &planned.choices, row).ok();
        Ok(card.map(|made| Shown {
            card: CardAsView {
                kind: made.new.kind,
                front: made.new.front,
                back: made.new.back,
                extra: made.new.extra,
                choices: Vec::new(),
                tags: made.new.tags,
                images: 0,
                lacks: made.lacks.map(SkipView::from),
            },
            images: made.images,
            inline: made.inline,
        }))
    }
}

/// Those of `cards` that this import leaves as they are, as they are here.
fn kept<'a, L: LibraryAccess>(
    cards: impl IntoIterator<Item = &'a TableCard>,
    library: &L,
) -> Result<HashMap<CardId, CardDetail>, CommandError> {
    let ids: Vec<CardId> = cards.into_iter().filter_map(TableCard::kept).collect();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let found =
        library.with(|lib| ids.iter().map(|&id| lib.card(id)).collect::<kata_core::Result<Vec<_>>>())?;
    Ok(found.into_iter().flatten().map(|card| (card.id, card)).collect())
}

/// A plan built, with what it was built from.
pub(crate) struct Planned {
    pub plan: ImportPlan,
    pub choices: Choices,
    /// For text, what each column was taken for.
    pub roles: Vec<Role>,
}

impl Planned {
    /// Every tag on a row, left out or not: a deck's, or one card's in it.
    pub fn tags(&self, path: &[String], card: Option<&str>) -> Vec<TagView> {
        let table = &self.plan.table;
        let tags = match card {
            None => table.tags(&self.choices, path),
            Some(key) => {
                let card = table.card(path, key);
                card.map_or_else(Vec::new, |card| table.card_tags(&self.choices, path, card))
            }
        };
        tags.iter().map(TagView::from).collect()
    }
}
