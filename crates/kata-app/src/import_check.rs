// SPDX-License-Identifier: AGPL-3.0-or-later
//! Cards that lack something, and a source type's cards with their fields,
//! as the page sends and is sent them.

use kata_core::model::CardKind;
use kata_import::plan::{
    self, Alone, Check, CheckGroup, Choices, FieldText, Fill, Settle, SkipWhy, Stands, TableCard, Tick,
    TypeChoice, With,
};
use serde::{Deserialize, Serialize};

use crate::import_table::{FieldSide, MAX_CARDS, Planned, Reading, TagView};
use crate::import_view::{CardAt, SkipView};

/// What a source type's cards were chosen to come in as.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TypeOptions {
    pub kind: Option<CardKind>,
    /// Its cards stay out.
    #[serde(default)]
    pub out: bool,
}

impl From<TypeOptions> for TypeChoice {
    fn from(TypeOptions { kind, out }: TypeOptions) -> TypeChoice {
        TypeChoice { kind, out }
    }
}

/// What stands in for a side: a field by its place, or words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum WithOption {
    Field(usize),
    Words(String),
}

impl From<&WithOption> for With {
    fn from(with: &WithOption) -> With {
        match with {
            WithOption::Field(at) => With::Field(*at),
            WithOption::Words(words) => With::Words(words.clone()),
        }
    }
}

impl From<&With> for WithOption {
    fn from(with: &With) -> WithOption {
        match with {
            With::Field(at) => WithOption::Field(*at),
            With::Words(words) => WithOption::Words(words.clone()),
        }
    }
}

/// What a card settled is given for each side it lacked.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FillOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub front: Option<WithOption>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub back: Option<WithOption>,
}

impl From<&Fill> for FillOptions {
    fn from(Fill { front, back }: &Fill) -> FillOptions {
        FillOptions { front: front.as_ref().map(WithOption::from), back: back.as_ref().map(WithOption::from) }
    }
}

/// How a card that lacks something was settled.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum SettleOption {
    Keep(FillOptions),
    Out,
    /// It is asked about again, whatever its type settles.
    Asked,
}

impl From<&SettleOption> for Settle {
    fn from(settle: &SettleOption) -> Settle {
        match settle {
            SettleOption::Keep(FillOptions { front, back }) => Settle::Keep(Fill {
                front: front.as_ref().map(With::from),
                back: back.as_ref().map(With::from),
            }),
            SettleOption::Out => Settle::Out,
            SettleOption::Asked => Settle::Asked,
        }
    }
}

/// How one card was settled by itself.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AloneOptions {
    /// What it lacked then.
    pub why: SkipView,
    pub settle: SettleOption,
    /// Which of its fields held something then.
    #[serde(default)]
    pub held: Option<Vec<bool>>,
}

impl From<&AloneOptions> for Alone {
    fn from(AloneOptions { why, settle, held }: &AloneOptions) -> Alone {
        Alone { why: (*why).into(), settle: settle.into(), held: held.clone() }
    }
}

/// How every card of a type that lacks the same was settled.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GroupOptions {
    /// The type's id; empty for text.
    pub r#type: String,
    pub why: SkipView,
    pub settle: SettleOption,
    /// Decks ticked since, by their paths: it isn't said of their cards.
    #[serde(default)]
    pub except: Vec<Vec<String>>,
}

/// How a card that lacks something stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StandsView {
    Asks,
    Kept,
    Left,
}

impl From<Stands> for StandsView {
    fn from(stands: Stands) -> StandsView {
        match stands {
            Stands::Asks => StandsView::Asks,
            Stands::Kept => StandsView::Kept,
            Stands::Left => StandsView::Left,
        }
    }
}

/// What a card lacks, or did until it was settled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckView {
    pub why: SkipView,
    pub stands: StandsView,
    /// Settled with its type's others.
    pub together: bool,
}

impl From<Check> for CheckView {
    fn from(check: Check) -> CheckView {
        CheckView { why: check.why.into(), stands: check.stands.into(), together: check.together }
    }
}

/// The cards of one type that lack the same.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupView {
    pub r#type: String,
    pub why: SkipView,
    pub cards: u32,
    /// Those still to settle.
    pub asks: u32,
    /// Those of them settled by themselves, or given their other side.
    pub alone: Vec<CardAt>,
    /// Those that were settled and come in.
    pub kept: u32,
    /// Those settled together, not each by itself.
    pub together: u32,
}

impl From<&CheckGroup> for GroupView {
    fn from(group: &CheckGroup) -> GroupView {
        GroupView {
            r#type: group.type_id.clone(),
            why: group.why.into(),
            cards: group.cards,
            asks: group.asks,
            alone: group.alone.iter().cloned().map(|(key, path)| CardAt { key, path }).collect(),
            kept: group.kept,
            together: group.together,
        }
    }
}

/// Which notes a page is asked for: a type's in one deck, or those of a
/// type that lack the same.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NotesOf {
    /// The type's id; empty for text.
    pub r#type: String,
    pub within: NotesIn,
    /// Starts the page at one looked for, or gives an empty page.
    #[serde(default)]
    pub seek: Option<Seek>,
}

/// The note a page is to start at.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum Seek {
    /// The one with this key.
    Card(String),
    /// The first still to settle, from the page's place on.
    Asks,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum NotesIn {
    /// The deck itself, not those inside it.
    Deck(Vec<String>),
    Lacking(SkipView),
}

/// One field of a note, as it reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldTextView {
    pub text: String,
    /// The address of the picture it shows, if it can be shown now; until
    /// then, the file's name for it.
    pub picture: Option<String>,
    /// Whether it would give a card anything.
    pub holds: bool,
}

impl From<FieldText> for FieldTextView {
    fn from(FieldText { text, picture, holds }: FieldText) -> FieldTextView {
        FieldTextView { text, picture, holds }
    }
}

/// One note, with its fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteRowView {
    /// What its choices are sent by.
    pub key: String,
    /// The deck it's in.
    pub path: Vec<String>,
    /// The first line of its front, or of what it has.
    pub front: String,
    pub fields: Vec<FieldTextView>,
    /// Where each field goes, as its type says.
    pub sides: Vec<FieldSide>,
    pub check: Option<CheckView>,
    /// What it was given for one side, while it waits for the other.
    pub given: Option<FillOptions>,
    pub tags: Vec<TagView>,
}

/// A page of notes.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotesView {
    pub notes: Vec<NoteRowView>,
    /// The place of the first of them.
    pub from: usize,
    /// For the first page of notes that lack something: how many still to
    /// settle have something in each field.
    pub holding: Vec<u32>,
}

impl Reading {
    /// The notes `of` names, from the `from`th, `count` of them at most.
    pub(crate) fn notes(&self, planned: &Planned, of: &NotesOf, from: usize, count: usize) -> NotesView {
        let table = &planned.plan.table;
        let cards: Vec<(&[String], &TableCard)> = match &of.within {
            NotesIn::Deck(path) => {
                let own = table.cards(path).iter().filter(|card| card.type_id() == of.r#type);
                own.map(|card| (path.as_slice(), card)).collect()
            }
            NotesIn::Lacking(why) => table.lacking(&of.r#type, SkipWhy::from(*why)).collect(),
        };
        let asks = |card: &TableCard| card.check.is_some_and(|c| c.stands == Stands::Asks);
        let start = match &of.seek {
            None => Some(from),
            Some(Seek::Card(key)) => cards.iter().position(|(_, card)| card.key == *key),
            Some(Seek::Asks) => (from..cards.len()).find(|&at| asks(cards[at].1)),
        };
        let mut holding = Vec::new();
        if start == Some(0) && of.seek.is_none() && matches!(of.within, NotesIn::Lacking(_)) {
            cards.iter().filter(|(_, c)| asks(c)).for_each(|(_, c)| self.count_holding(c, &mut holding));
        }
        let from = start.unwrap_or(cards.len());
        let page = cards.iter().skip(from).take(count.min(MAX_CARDS));
        NotesView { notes: page.map(|(path, card)| self.note(planned, path, card)).collect(), from, holding }
    }

    fn note(&self, planned: &Planned, path: &[String], card: &TableCard) -> NoteRowView {
        let Planned { plan, choices, roles } = planned;
        let mut tags = plan.table.card_tags(choices, path, card);
        tags.retain(|t| t.tick != Tick::Off);
        NoteRowView {
            key: card.key.clone(),
            path: path.to_vec(),
            front: self.line(roles, choices, card),
            fields: self.fields(card).into_iter().map(FieldTextView::from).collect(),
            sides: self.sides(planned, choices, card),
            check: card.check.map(CheckView::from),
            given: card.given.as_deref().map(FillOptions::from),
            tags: tags.iter().map(TagView::from).collect(),
        }
    }

    /// Each field, or column, of the note `card` was made from.
    pub(crate) fn fields(&self, card: &TableCard) -> Vec<FieldText> {
        use kata_import::file::Source;
        match (&self.source, self.index()) {
            (Source::Package(package), Some(index)) => plan::note_fields(package, index, card.note),
            (Source::Text(text), _) => {
                let row = text.rows.get(card.note + usize::from(text.header));
                row.map_or_else(Vec::new, |row| row.iter().map(|cell| FieldText::of_words(cell)).collect())
            }
            _ => Vec::new(),
        }
    }

    fn sides(&self, planned: &Planned, choices: &Choices, card: &TableCard) -> Vec<FieldSide> {
        use kata_import::file::Source;
        match (&self.source, self.index()) {
            (Source::Package(package), Some(index)) => plan::note_sides(package, index, choices, card.note)
                .into_iter()
                .map(FieldSide::from)
                .collect(),
            (Source::Text(_), _) => planned.roles.iter().map(|&role| FieldSide::from(role)).collect(),
            _ => Vec::new(),
        }
    }
}
