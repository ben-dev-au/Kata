// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the Import screens are sent: a plan's counts and table, how an
//! import is going, and what it wrote. Never a path, and never the plan's
//! cards but by a page of the table.

use std::collections::{BTreeMap, HashMap, HashSet};

use kata_core::ids::CollectionId;
use kata_core::model::CardKind;
use kata_core::store::ImportCollection;
use kata_import::apply::{ImportSummary, Progress, Stage};
use kata_import::plan::{self, Again, CheckGroup, Choices, ImportPlan, SkipWhy, Together, Why};
use kata_import::text::Role;
use serde::{Deserialize, Serialize};

use crate::import_check::{AloneOptions, GroupOptions, GroupView, TypeOptions};
use crate::import_table::{DeckRowView, FieldSide, RowOptions};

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

/// The choices a plan is built with. Only what was chosen is sent: a row
/// unnamed here follows the one above it, then the file.
#[derive(Debug, Default, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanOptions {
    #[serde(default)]
    pub again: AgainChoice,
    /// Cards deleted here come back, as new cards.
    #[serde(default)]
    pub restore: bool,
    /// For text, what each column holds.
    pub roles: Option<Vec<ColumnRole>>,
    /// By the deck's path in the file, top first; the empty path is everything.
    #[serde(default)]
    pub decks: Vec<DeckOptions>,
    /// By the card's key.
    #[serde(default)]
    pub cards: HashMap<String, RowOptions>,
    /// Where each source type's fields go, by the type's id.
    #[serde(default)]
    pub fields: BTreeMap<String, Vec<FieldSide>>,
    /// What each source type's cards come in as, by the type's id.
    #[serde(default)]
    pub types: HashMap<String, TypeOptions>,
    /// How each card that lacks something was settled, by its key.
    #[serde(default)]
    pub settled: HashMap<String, AloneOptions>,
    /// How those of a type that lack the same were settled together.
    #[serde(default)]
    pub groups: Vec<GroupOptions>,
}

/// What was chosen on a deck's row.
#[derive(Debug, Default, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeckOptions {
    pub path: Vec<String>,
    pub row: RowOptions,
}

impl PlanOptions {
    /// These as the planner takes them, all but the names taken here; `here`
    /// as in [`RowOptions::choice`].
    #[must_use]
    pub fn choices(&self, here: &HashMap<CollectionId, String>) -> Choices {
        let row = |row: &RowOptions| row.choice(here);
        Choices {
            again: self.again.into(),
            restore: self.restore,
            decks: self.decks.iter().map(|d| (d.path.clone(), row(&d.row))).collect(),
            cards: self.cards.iter().map(|(key, card)| (key.clone(), row(card))).collect(),
            fields: self
                .fields
                .iter()
                .map(|(id, sides)| (id.clone(), sides.iter().map(|&s| s.into()).collect()))
                .collect(),
            types: self.types.iter().map(|(id, said)| (id.clone(), (*said).into())).collect(),
            // The person is there to settle what a card lacks.
            asks: true,
            settled: self.settled.iter().map(|(key, alone)| (key.clone(), alone.into())).collect(),
            groups: self.groups.iter().enumerate().fold(HashMap::new(), |mut groups, (at, g)| {
                let of: &mut Vec<_> = groups.entry((g.r#type.clone(), g.why.into())).or_default();
                of.push(Together { at, settle: (&g.settle).into(), except: g.except.clone() });
                groups
            }),
            taken: HashSet::new(),
        }
    }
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
    /// The collections its decks go to, then any others its cards here are
    /// in; the table's rows name them by place.
    pub collections: Vec<IntoView>,
    /// Cards that will be written, new and matched.
    pub cards: u32,
    /// The table: everything, then each deck after the one it's in.
    pub rows: Vec<DeckRowView>,
    /// The deck each card with a choice of its own is in, for choices kept
    /// from an earlier export.
    pub cards_at: Vec<CardAt>,
    pub types: Vec<TypeView>,
    /// The cards that lack something, by their type and what that is, the
    /// smallest group first.
    pub checks: Vec<GroupView>,
    /// What the file holds, whatever is chosen.
    pub in_file: InFileView,
    pub content: ContentView,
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
pub struct CardAt {
    pub key: String,
    pub path: Vec<String>,
    /// What the card reads, while how it was settled by itself holds: to be
    /// told if it's settled so again in a later import.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reads: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IntoView {
    /// None for no collection.
    pub name: Option<String>,
    /// None for one the import makes, and for no collection.
    pub id: Option<String>,
}

/// A collection an import's new cards went to, or none, with neither name
/// nor id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WentIntoView {
    pub name: Option<String>,
    pub id: Option<String>,
    /// Its place in the plan's list, where it may have had no id yet or
    /// another name.
    pub at: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TypeView {
    /// What its fields' choices are sent by.
    pub id: String,
    pub name: String,
    pub kind: CardKind,
    pub stock: bool,
    pub styled: bool,
    pub notes: u32,
    pub fields: Vec<FieldView>,
    /// Its cards were chosen to stay out.
    pub out: bool,
    /// The field that holds the shapes over a picture, which has no words.
    pub shapes: Option<usize>,
    /// The side none of its fields fill, which each of its cards lacks.
    pub lacks: Option<FieldSide>,
}

/// What a file holds.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InFileView {
    pub reviews: u32,
    pub images: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldView {
    pub name: String,
    pub side: FieldSide,
    /// Where it goes unless chosen.
    pub usual: FieldSide,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentView {
    /// Cards that had a video, web page or script, which don't come in.
    pub removed: u32,
    /// Fields too tangled to convert, kept as plain text.
    pub read_as_text: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressView {
    pub new: u32,
    pub review: u32,
    pub learning: u32,
    pub suspended: u32,
    pub partly_suspended: u32,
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
    /// Cards that take the file's version under Update, and under Replace.
    pub to_update: u32,
    pub to_replace: u32,
    /// Pictures' cards that gain questions under Add new only.
    pub to_add_to: u32,
    pub added: u32,
    pub new_answers: u32,
    pub edited_in_kata: u32,
    pub deleted_in_kata: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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
    Pictures,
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
    /// Where new cards were sent.
    pub collections: Vec<WentIntoView>,
    /// Where the decks that took them are as it ends.
    pub now_in: Vec<IntoView>,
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

fn existing(id: CollectionId, name: impl Fn(CollectionId) -> String) -> IntoView {
    IntoView { name: Some(name(id)), id: Some(id.to_string()) }
}

#[must_use]
pub fn summary(done: &ImportSummary, total: u32, name: impl Fn(CollectionId) -> String) -> SummaryView {
    let mut now_in: Vec<IntoView> = done
        .now_in
        .iter()
        .map(|id| id.map_or(IntoView { name: None, id: None }, |id| existing(id, &name)))
        .collect();
    // No collection comes last, as on Home.
    now_in.sort_by_key(|into| into.id.is_none());
    SummaryView {
        added: done.added,
        updated: done.updated,
        answers: done.answers,
        collections: done
            .collections
            .iter()
            .map(|&(at, id)| WentIntoView { name: id.map(&name), id: id.map(|id| id.to_string()), at })
            .collect(),
        now_in,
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
    list.iter().map(|&(why, count)| Count { why: why.into(), count }).collect()
}

/// Those left out that can't be settled: the rest are asked about.
fn not_asked(list: &[(SkipWhy, u32)], checks: &[CheckGroup]) -> Vec<Count<SkipView>> {
    let asked = |why| checks.iter().filter(|g| g.why == why).map(|g| g.asks).sum::<u32>();
    let left = list.iter().map(|&(why, count)| (why, count.saturating_sub(asked(why))));
    skipped(&left.filter(|&(_, count)| count > 0).collect::<Vec<_>>())
}

impl From<SkipWhy> for SkipView {
    fn from(why: SkipWhy) -> SkipView {
        match why {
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
            SkipWhy::Pictures => SkipView::Pictures,
        }
    }
}

impl From<SkipView> for SkipWhy {
    fn from(why: SkipView) -> SkipWhy {
        match why {
            SkipView::ImageOcclusion => SkipWhy::ImageOcclusion,
            SkipView::TooLarge => SkipWhy::TooLarge,
            SkipView::NoCards => SkipWhy::NoCards,
            SkipView::BadId => SkipWhy::BadId,
            SkipView::EmptyFront => SkipWhy::EmptyFront,
            SkipView::EmptyBack => SkipWhy::EmptyBack,
            SkipView::NoCloze => SkipWhy::NoCloze,
            SkipView::Repeat => SkipWhy::Repeat,
            SkipView::AlreadyHere => SkipWhy::AlreadyHere,
            SkipView::DeletedHere => SkipWhy::DeletedHere,
            SkipView::Pictures => SkipWhy::Pictures,
        }
    }
}

/// What the page is told of `plan`, made with `choices`. `name` names a
/// collection already here.
pub fn plan_view(
    plan: &ImportPlan,
    choices: &Choices,
    file: &str,
    chosen: AgainChoice,
    name: impl Fn(CollectionId) -> String,
    columns: Option<ColumnsView>,
) -> PlanView {
    let checks = plan.table.checks(choices);
    PlanView {
        version: 0,
        file: file.to_string(),
        source: plan.source.clone(),
        collections: plan
            .collections
            .iter()
            .map(|into| match into {
                ImportCollection::New(name) => IntoView { name: Some(name.clone()), id: None },
                ImportCollection::Existing(id) => existing(*id, &name),
                ImportCollection::Nowhere => IntoView { name: None, id: None },
            })
            .collect(),
        cards: u32::try_from(plan.cards.len()).unwrap_or(u32::MAX),
        rows: plan.table.rows(choices, &plan.collections).iter().map(DeckRowView::from).collect(),
        cards_at: plan
            .table
            .chosen_cards(choices)
            .into_iter()
            .map(|(card, path)| CardAt {
                key: card.key.clone(),
                path: path.to_vec(),
                reads: card.reads.clone(),
            })
            .collect(),
        types: plan.types.iter().map(type_view).collect(),
        checks: checks.iter().map(GroupView::from).collect(),
        in_file: InFileView::default(),
        content: ContentView { removed: plan.content.removed, read_as_text: plan.content.read_as_text },
        progress: ProgressView {
            new: plan.progress.new,
            review: plan.progress.review,
            learning: plan.progress.learning,
            suspended: plan.progress.suspended,
            partly_suspended: plan.progress.partly_suspended,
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
            to_update: a.to_update,
            to_replace: a.to_replace,
            to_add_to: a.to_add_to,
            added: a.added,
            new_answers: a.new_answers,
            edited_in_kata: u32::try_from(a.edited_in_kata.len()).unwrap_or(u32::MAX),
            deleted_in_kata: a.deleted_in_kata,
        }),
        chosen,
        skipped: not_asked(&plan.skipped, &checks),
        columns,
        comes_back: Vec::new(),
    }
}

fn type_view(t: &plan::PlannedType) -> TypeView {
    TypeView {
        id: t.id.clone(),
        name: t.name.clone(),
        kind: t.kind,
        stock: t.stock,
        styled: t.styled,
        notes: t.notes,
        fields: t
            .fields
            .iter()
            .zip(&t.usual)
            .map(|((name, side), usual)| FieldView {
                name: name.clone(),
                side: (*side).into(),
                usual: (*usual).into(),
            })
            .collect(),
        out: t.out,
        shapes: t.shapes,
        lacks: t.lacks.map(FieldSide::from),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_collection_is_named_last_of_where_an_import_went() {
        let uni = CollectionId::new();
        let done = ImportSummary { now_in: [None, Some(uni)].into(), ..ImportSummary::default() };
        let names: Vec<_> =
            summary(&done, 0, |_| "Uni".into()).now_in.into_iter().map(|into| into.name).collect();
        assert_eq!(names, [Some("Uni".into()), None]);
    }
}
