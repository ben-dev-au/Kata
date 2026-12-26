// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the Import screens are sent: a plan's counts and examples, how an
//! import is going, and what it wrote. Never a path, and never the plan's
//! cards beyond a few examples.

use std::collections::HashMap;

use kata_core::model::CardKind;
use kata_core::store::ImportCollection;
use kata_import::apply::{ImportSummary, Progress, Stage};
use kata_import::plan::{Again, Example, ImportPlan, PlannedCard, Side, SkipWhy, TypeKind, Why};
use kata_import::text::Role;
use kata_import::{Note, Package};
use serde::{Deserialize, Serialize};

/// How a file's cards that are already here come in again (decision 85).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AgainChoice {
    #[default]
    Update,
    Replace,
    ReadAgain,
    AddNewOnly,
}

impl From<AgainChoice> for Again {
    fn from(choice: AgainChoice) -> Again {
        match choice {
            AgainChoice::Update => Again::Update,
            AgainChoice::Replace => Again::Replace,
            AgainChoice::ReadAgain => Again::ReadAgain,
            AgainChoice::AddNewOnly => Again::AddNewOnly,
        }
    }
}

/// What a text file's column holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ColumnRole {
    Front,
    Back,
    Extra,
    Tags,
    Skip,
}

impl From<ColumnRole> for Role {
    fn from(role: ColumnRole) -> Role {
        match role {
            ColumnRole::Front => Role::Front,
            ColumnRole::Back => Role::Back,
            ColumnRole::Extra => Role::Extra,
            ColumnRole::Tags => Role::Tags,
            ColumnRole::Skip => Role::Skip,
        }
    }
}

impl From<Role> for ColumnRole {
    fn from(role: Role) -> ColumnRole {
        match role {
            Role::Front => ColumnRole::Front,
            Role::Back => ColumnRole::Back,
            Role::Extra => ColumnRole::Extra,
            Role::Tags => ColumnRole::Tags,
            Role::Skip => ColumnRole::Skip,
        }
    }
}

/// The choices a plan is built with: how cards already here come in, and
/// for text, what each column holds and the kind of card a row makes.
#[derive(Debug, Default, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanOptions {
    #[serde(default)]
    pub again: AgainChoice,
    pub roles: Option<Vec<ColumnRole>>,
    pub kind: Option<CardKind>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanView {
    /// Which plan this is; Import names it, so only the plan shown is written.
    pub version: u32,
    /// The file's name as chosen, or empty for pasted text.
    pub file: String,
    /// Where the cards come from, in words: "Anki", "Mochi", "Quizlet"…
    pub source: String,
    /// The collection the cards go to.
    pub collection: String,
    /// Whether that collection is one already here.
    pub joins: bool,
    /// Cards that will be written, new and matched.
    pub cards: u32,
    pub decks: Vec<DeckView>,
    pub types: Vec<TypeView>,
    pub content: ContentView,
    pub examples: Vec<ExampleSet>,
    pub progress: ProgressView,
    pub media: MediaView,
    /// Present only when the file matches cards already here.
    pub again: Option<AgainView>,
    /// The way in the plan was built for.
    pub chosen: AgainChoice,
    pub skipped: Vec<Count<SkipView>>,
    /// For text: its columns and what each holds.
    pub columns: Option<ColumnsView>,
    /// The archived collection and decks the import adds to or updates,
    /// which it puts back from Archived, top first.
    pub comes_back: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeckView {
    pub path: Vec<String>,
    pub name: String,
    pub cards: u32,
    pub due: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TypeView {
    pub name: String,
    /// A card kind, or `imageOcclusion` (left out, decision 91).
    pub kind: String,
    pub stock: bool,
    pub styled: bool,
    pub notes: u32,
    pub fields: Vec<FieldView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldView {
    pub name: String,
    /// `front`, `back`, `extra` or `out`.
    pub side: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentView {
    pub code_blocks: u32,
    pub code_stated: u32,
    pub code_from_deck: u32,
    pub code_guessed: u32,
    pub maths: u32,
    pub colour: u32,
    pub kept_html: u32,
    pub sounds: u32,
    pub removed: u32,
    pub images: u32,
    pub links: u32,
    pub read_as_text: u32,
    pub missing: Vec<String>,
}

/// Up to six cards that show one kind of change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExampleSet {
    pub what: &'static str,
    pub cards: Vec<ExampleCard>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExampleCard {
    /// The source's own fields, as text; empty for text, whose rows are
    /// shown in the columns instead.
    pub before: Vec<SourceField>,
    /// The card as it comes in, for `previewCard`.
    pub after: AfterCard,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceField {
    pub name: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AfterCard {
    pub kind: CardKind,
    pub front: String,
    pub back: String,
    pub extra: String,
    pub deck: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressView {
    pub new: u32,
    pub review: u32,
    pub learning: u32,
    pub suspended: u32,
    pub partly_suspended: u32,
    pub overdue: u32,
    pub answers: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaView {
    pub images: u32,
    pub sounds: u32,
    pub kept_bytes: u64,
    pub not_kept: Vec<NotKept>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotKept {
    pub name: String,
    /// `sound`, `notAnImage`, `tooLarge` or `missing`.
    pub why: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgainView {
    pub same: u32,
    pub changed: u32,
    /// Cards made again from the file under Read again.
    pub to_read: u32,
    pub added: u32,
    pub new_answers: u32,
    pub edited_in_kata: u32,
    pub deleted_in_kata: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SkipView {
    ImageOcclusion,
    TooLarge,
    NoCards,
    BadId,
    EmptyFront,
    EmptyBack,
    NoCloze,
    Repeat,
    AlreadyHere,
    DeletedHere,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Count<T> {
    pub why: T,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnsView {
    /// Each column's heading: the file's own, or "Column 1" and on.
    pub names: Vec<String>,
    pub roles: Vec<ColumnRole>,
    /// The first few rows, for choosing roles by.
    pub sample: Vec<Vec<String>>,
    /// The kind of card a row without a cloze makes.
    pub kind: CardKind,
}

/// How an import is going.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum RunView {
    /// Not started.
    Waiting,
    Running {
        done: u32,
        total: u32,
        stage: &'static str,
    },
    Done {
        summary: SummaryView,
    },
    Failed {
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryView {
    pub added: u32,
    pub updated: u32,
    pub answers: u32,
    pub moved_from_future: u32,
    pub not_kept: Vec<NotKept>,
    pub skipped: Vec<Count<SkipView>>,
    /// Cards written when Stop was pressed; none when it finished.
    pub stopped_at: Option<u32>,
    /// The cards the plan held.
    pub total: u32,
}

#[must_use]
pub fn running(progress: Progress) -> RunView {
    RunView::Running {
        done: progress.done,
        total: progress.total,
        stage: match progress.stage {
            Stage::Media => "media",
            Stage::Cards => "cards",
        },
    }
}

#[must_use]
pub fn summary(done: &ImportSummary, total: u32) -> SummaryView {
    SummaryView {
        added: done.added,
        updated: done.updated,
        answers: done.answers,
        moved_from_future: done.moved_from_future,
        not_kept: not_kept(&done.not_kept),
        skipped: skipped(&done.skipped),
        stopped_at: done.stopped_at,
        total,
    }
}

fn not_kept(list: &[(String, Why)]) -> Vec<NotKept> {
    list.iter()
        .map(|(name, why)| NotKept {
            name: name.clone(),
            why: match why {
                Why::Sound => "sound",
                Why::NotAnImage => "notAnImage",
                Why::TooLarge => "tooLarge",
                Why::Missing => "missing",
            },
        })
        .collect()
}

fn skipped(list: &[(SkipWhy, u32)]) -> Vec<Count<SkipView>> {
    list.iter()
        .map(|&(why, count)| Count {
            why: match why {
                SkipWhy::ImageOcclusion => SkipView::ImageOcclusion,
                SkipWhy::TooLarge => SkipView::TooLarge,
                SkipWhy::NoCards => SkipView::NoCards,
                SkipWhy::BadId => SkipView::BadId,
                SkipWhy::EmptyFront => SkipView::EmptyFront,
                SkipWhy::EmptyBack => SkipView::EmptyBack,
                SkipWhy::NoCloze => SkipView::NoCloze,
                SkipWhy::Repeat => SkipView::Repeat,
                SkipWhy::AlreadyHere => SkipView::AlreadyHere,
                SkipWhy::DeletedHere => SkipView::DeletedHere,
            },
            count,
        })
        .collect()
}

const fn example_name(example: Example) -> &'static str {
    match example {
        Example::Code => "code",
        Example::Maths => "maths",
        Example::Colour => "colour",
        Example::KeptHtml => "keptHtml",
        Example::Sound => "sound",
        Example::Removed => "removed",
        Example::MissingImage => "missingImage",
        Example::ReadAsText => "readAsText",
        Example::Custom => "custom",
        Example::Styled => "styled",
        Example::PartlySuspended => "partlySuspended",
    }
}

const fn side_name(side: Side) -> &'static str {
    match side {
        Side::Front => "front",
        Side::Back => "back",
        Side::Extra => "extra",
        Side::Out => "out",
    }
}

fn kind_name(kind: TypeKind) -> String {
    match kind {
        TypeKind::ImageOcclusion => "imageOcclusion".into(),
        TypeKind::Card(kind) => {
            serde_json::to_value(kind).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default()
        }
    }
}

/// What the page is told of `plan`. `package` gives the examples' own
/// fields; `collection_name` names an existing collection the plan joins.
pub fn plan_view(
    plan: &ImportPlan,
    file: &str,
    chosen: AgainChoice,
    package: Option<&Package>,
    collection_name: impl FnOnce(kata_core::ids::CollectionId) -> String,
    columns: Option<ColumnsView>,
) -> PlanView {
    let (collection, joins) = match &plan.collection {
        ImportCollection::New(name) => (name.clone(), false),
        ImportCollection::Existing(id) => (collection_name(*id), true),
    };
    let notes = package.map_or_else(HashMap::new, |p| examples_notes(plan, p));
    let c = &plan.content;
    PlanView {
        version: 0,
        file: file.to_string(),
        source: plan.source.clone(),
        collection,
        joins,
        cards: u32::try_from(plan.cards.len()).unwrap_or(u32::MAX),
        decks: plan
            .decks
            .iter()
            .map(|d| DeckView { path: d.path.clone(), name: d.name.clone(), cards: d.cards, due: d.due })
            .collect(),
        types: plan
            .types
            .iter()
            .map(|t| TypeView {
                name: t.name.clone(),
                kind: kind_name(t.kind),
                stock: t.stock,
                styled: t.styled,
                notes: t.notes,
                fields: t
                    .fields
                    .iter()
                    .map(|(name, side)| FieldView { name: name.clone(), side: side_name(*side) })
                    .collect(),
            })
            .collect(),
        content: ContentView {
            code_blocks: c.code_blocks,
            code_stated: c.code_stated,
            code_from_deck: c.code_from_deck,
            code_guessed: c.code_guessed,
            maths: c.maths,
            colour: c.colour,
            kept_html: c.kept_html,
            sounds: c.sounds,
            removed: c.removed,
            images: c.images,
            links: c.links,
            read_as_text: c.read_as_text,
            missing: c.missing.clone(),
        },
        examples: plan
            .examples
            .iter()
            .map(|(&what, cards)| ExampleSet {
                what: example_name(what),
                cards: cards
                    .iter()
                    .filter_map(|&i| plan.cards.get(i))
                    .map(|planned| example(planned, package, &notes))
                    .collect(),
            })
            .filter(|set| !set.cards.is_empty())
            .collect(),
        progress: ProgressView {
            new: plan.progress.new,
            review: plan.progress.review,
            learning: plan.progress.learning,
            suspended: plan.progress.suspended,
            partly_suspended: plan.progress.partly_suspended,
            overdue: plan.progress.overdue,
            answers: plan.progress.answers,
        },
        media: MediaView {
            images: plan.media.images,
            sounds: plan.media.sounds,
            kept_bytes: plan.media.kept_bytes,
            not_kept: not_kept(&plan.media.not_kept),
        },
        again: plan.again.as_ref().map(|a| AgainView {
            same: a.same,
            changed: a.changed,
            to_read: a.to_read,
            added: a.added,
            new_answers: a.new_answers,
            edited_in_kata: u32::try_from(a.edited_in_kata.len()).unwrap_or(u32::MAX),
            deleted_in_kata: a.deleted_in_kata,
        }),
        chosen,
        skipped: skipped(&plan.skipped),
        columns,
        comes_back: Vec::new(),
    }
}

/// The notes behind the example cards, by their source id: found once,
/// for the few dozen examples at most.
fn examples_notes<'a>(plan: &ImportPlan, package: &'a Package) -> HashMap<String, &'a Note> {
    let wanted: std::collections::HashSet<&str> = plan
        .examples
        .values()
        .flatten()
        .filter_map(|&i| plan.cards.get(i)?.card.source.as_ref().map(|s| s.id.as_str()))
        .collect();
    let prefix = kata_import::plan::source_prefix(package.source);
    package
        .notes
        .iter()
        .filter_map(|note| {
            let id = if note.guid.starts_with(prefix) {
                note.guid.clone()
            } else {
                format!("{prefix}{}", note.guid)
            };
            wanted.contains(id.as_str()).then_some((id, note))
        })
        .collect()
}

fn example(planned: &PlannedCard, package: Option<&Package>, notes: &HashMap<String, &Note>) -> ExampleCard {
    let card = &planned.card;
    let before = card.source.as_ref().and_then(|s| notes.get(&s.id)).map_or_else(Vec::new, |note| {
        let names = package.and_then(|p| p.types.get(&note.mid)).map_or(&[][..], |t| t.fields.as_slice());
        note.fields
            .iter()
            .enumerate()
            .filter(|(_, text)| !text.trim().is_empty())
            .map(|(i, text)| SourceField {
                name: names.get(i).cloned().unwrap_or_else(|| format!("Field {}", i + 1)),
                text: text.clone(),
            })
            .collect()
    });
    ExampleCard {
        before,
        after: AfterCard {
            kind: card.new.kind,
            front: card.new.front.clone(),
            back: card.new.back.clone(),
            extra: card.new.extra.clone(),
            deck: card.deck.clone(),
        },
    }
}
