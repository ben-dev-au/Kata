// SPDX-License-Identifier: AGPL-3.0-or-later
//! The plan for a package (Anki or Mochi): notes become cards, decks become
//! nested decks in one collection, graded answers come with their cards, and
//! a file that matches cards already here comes in as the person chose.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::num::NonZeroU16;

use kata_core::event::SourceMark;
use kata_core::ids::{CollectionId, DeviceId, EventId, PromptKey};
use kata_core::model::{CardKind, Grade, NewCard};
use kata_core::prompts::prompt_keys;
use kata_core::scheduler::{DAY_MS, DEFAULT_RETENTION, ReviewEntry, Scheduler};
use kata_core::store::{ImportCard, ImportCollection, ImportReview, MAX_SOURCE_ID_BYTES, SourceState};

use super::classify::{Classified, classify};
use super::{
    Again, AgainCounts, Example, ImportPlan, MediaPlan, PlannedCard, PlannedDeck, PlannedType, Progress,
    Side, SkipWhy, Skips, TypeKind, Why, deck_name, dedupe, example, examples_of, source_prefix,
};
use crate::convert::escape::escape;
use crate::convert::{Changes, ConvertOptions, language_from_deck, markdown_as_written, to_markdown_after};
use crate::package::{Note, Package, SourceCard, SourceKind, SourceReview, SourceState as CardState};

/// Images Kata keeps, by extension, up to [`IMAGE_BYTES`].
const IMAGES: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];
const SOUNDS: [&str; 6] = ["mp3", "ogg", "wav", "m4a", "flac", "opus"];
const IMAGE_BYTES: u64 = 20 << 20;

/// The plan for `package`. `known` is the library's cards from this kind of
/// file, by source id (`Library::sources`), and `now_ms` the import's start.
#[must_use]
#[allow(clippy::implicit_hasher, reason = "the app's lookups use the standard hasher")]
pub fn build(
    package: &Package,
    known: &HashMap<String, SourceState>,
    again: Again,
    now_ms: i64,
) -> ImportPlan {
    let index = Index::new(package);
    let mut plan = Planner::new(package, &index, known, again, now_ms);
    for note in &package.notes {
        plan.note(note);
    }
    plan.skips.add(SkipWhy::TooLarge, count(package.skipped.len()));
    plan.finish()
}

/// The package's cards, answers and types, looked up by id.
struct Index<'p> {
    cards: HashMap<i64, Vec<&'p SourceCard>>,
    answers: HashMap<i64, Vec<&'p SourceReview>>,
    types: HashMap<i64, Classified>,
    media: BTreeSet<String>,
}

impl<'p> Index<'p> {
    fn new(package: &'p Package) -> Self {
        let mut cards: HashMap<i64, Vec<&SourceCard>> = HashMap::new();
        for c in &package.cards {
            cards.entry(c.note).or_default().push(c);
        }
        for list in cards.values_mut() {
            list.sort_by_key(|c| (c.ord, c.id));
        }
        let mut answers: HashMap<i64, Vec<&SourceReview>> = HashMap::new();
        for r in &package.reviews {
            answers.entry(r.card).or_default().push(r);
        }
        let mut notes_of: HashMap<i64, Vec<&Note>> = HashMap::new();
        for n in &package.notes {
            notes_of.entry(n.mid).or_default().push(n);
        }
        let types = package
            .types
            .iter()
            .map(|(id, t)| (*id, classify(t, notes_of.get(id).into_iter().flatten().copied())))
            .collect();
        Index { cards, answers, types, media: package.media.keys().cloned().collect() }
    }
}

/// A note being planned: its type, the kind of card it becomes, and its deck.
struct From<'n> {
    note: &'n Note,
    t: &'n Classified,
    kind: CardKind,
    path: Vec<String>,
}

/// A note's fields as a Kata card, with what converting them changed.
struct Fields {
    new: NewCard,
    changes: Changes,
    inline: Vec<Vec<u8>>,
}

struct Planner<'a> {
    package: &'a Package,
    index: &'a Index<'a>,
    known: &'a HashMap<String, SourceState>,
    again: Again,
    now_ms: i64,
    seen: HashSet<String>,
    skips: Skips,
    counts: AgainCounts,
    matched_any: bool,
    /// Where the matched cards are, for the new ones to join.
    collections: BTreeMap<CollectionId, u32>,
    cards: Vec<PlannedCard>,
    content: Changes,
    examples: BTreeMap<Example, Vec<usize>>,
    progress: Progress,
    /// New cards by deck path.
    decks: BTreeMap<Vec<String>, u32>,
    /// Each new prompt's answers and its deck, folded at the end to count
    /// what's due.
    histories: Vec<(Vec<String>, Vec<ReviewEntry>)>,
    device: DeviceId,
}

impl<'a> Planner<'a> {
    fn new(
        package: &'a Package,
        index: &'a Index<'a>,
        known: &'a HashMap<String, SourceState>,
        again: Again,
        now_ms: i64,
    ) -> Self {
        Planner {
            package,
            index,
            known,
            again,
            now_ms,
            seen: HashSet::new(),
            skips: Skips::default(),
            counts: AgainCounts::default(),
            matched_any: false,
            collections: BTreeMap::new(),
            cards: Vec::new(),
            content: Changes::default(),
            examples: BTreeMap::new(),
            progress: Progress::default(),
            decks: BTreeMap::new(),
            histories: Vec::new(),
            device: DeviceId::random(),
        }
    }

    fn note(&mut self, note: &Note) {
        let Some(t) = self.index.types.get(&note.mid) else {
            return self.skips.add(SkipWhy::NoCards, 1);
        };
        let TypeKind::Card(type_kind) = t.kind else {
            return self.skips.add(SkipWhy::ImageOcclusion, 1);
        };
        let Some(cards) = self.index.cards.get(&note.id).filter(|c| !c.is_empty()) else {
            return self.skips.add(SkipWhy::NoCards, 1);
        };
        let id = source_id(self.package.source, &note.guid);
        if note.guid.is_empty() || id.len() > MAX_SOURCE_ID_BYTES {
            return self.skips.add(SkipWhy::BadId, 1);
        }
        if !self.seen.insert(id.clone()) {
            return self.skips.add(SkipWhy::Repeat, 1);
        }
        // An optional reverse the note never made stays one-sided.
        let kind = if type_kind == CardKind::Reversed && !cards.iter().any(|c| c.ord == 1) {
            CardKind::Basic
        } else {
            type_kind
        };
        let answers = self.answers(cards, kind);
        let source = SourceMark { id, version: note.modified_s };
        // A note's cards may sit in several decks; the card goes to its first's.
        let path =
            self.package.decks.get(&cards[0].deck).cloned().unwrap_or_else(|| vec!["Default".to_string()]);
        let from = From { note, t, kind, path };
        match self.known.get(&source.id) {
            None => self.new_card(&from, cards, answers, source),
            Some(state) => self.matched(&from, answers, source, state),
        }
    }

    /// The note's graded answers, each once, as Kata prompts' answers.
    fn answers(&self, cards: &[&SourceCard], kind: CardKind) -> Vec<ImportReview> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for card in cards {
            let Some(key) = prompt_for(kind, card.ord) else { continue };
            for r in self.index.answers.get(&card.id).into_iter().flatten() {
                let Some(grade) = grade(r.grade) else { continue };
                if seen.insert((key, r.at_ms)) {
                    out.push(ImportReview { key, grade, at_ms: r.at_ms, duration_ms: r.duration_ms });
                }
            }
        }
        out.sort_by_key(|r| r.at_ms);
        out
    }

    fn new_card(
        &mut self,
        from: &From,
        cards: &[&SourceCard],
        mut answers: Vec<ImportReview>,
        source: SourceMark,
    ) {
        let Some(fields) = self.fields(from) else { return };
        keep_shown(&mut answers, &fields.new);
        let added = (!answers.is_empty()).then(|| {
            let made = match self.package.source {
                SourceKind::Anki => from.note.id,
                SourceKind::Mochi => answers[0].at_ms,
            };
            made.min(answers[0].at_ms).min(self.now_ms)
        });
        let suspended = cards.iter().filter(|c| c.suspended).count();
        let at = self.cards.len();
        if suspended == cards.len() {
            self.progress.suspended += 1;
        } else if suspended > 0 {
            self.progress.partly_suspended += 1;
            example(&mut self.examples, Example::PartlySuspended, at);
        }
        for c in cards.iter().filter(|c| !c.suspended) {
            match c.state {
                CardState::New => self.progress.new += 1,
                CardState::Review => self.progress.review += 1,
                CardState::Learning | CardState::Relearning => self.progress.learning += 1,
            }
        }
        self.history(&from.path, &answers);
        *self.decks.entry(from.path.clone()).or_default() += 1;
        self.counts.added += 1;
        let card = ImportCard {
            matched: None,
            take_fields: true,
            keep_edits: false,
            deck: from.path.clone(),
            new: fields.new,
            source: Some(source),
            added,
            suspended: suspended == cards.len(),
            reviews: answers,
        };
        self.push(card, from.t, fields.changes, fields.inline);
    }

    fn matched(&mut self, from: &From, answers: Vec<ImportReview>, source: SourceMark, state: &SourceState) {
        self.matched_any = true;
        if state.deleted {
            self.counts.deleted_in_kata += 1;
            return;
        }
        if let Some(c) = state.collection {
            *self.collections.entry(c).or_insert(0) += 1;
        }
        let changed = from.note.modified_s > state.version;
        if changed {
            self.counts.changed += 1;
        } else {
            self.counts.same += 1;
        }
        // An older file never takes back what a newer one gave.
        let readable = from.note.modified_s >= state.version && !state.edited_since;
        self.counts.to_read += u32::from(readable);
        let take_fields = match self.again {
            Again::AddNewOnly => return,
            Again::Update => changed && !state.edited_since,
            Again::ReadAgain => readable,
            // The file's version, older or newer, whenever the card holds another.
            Again::Replace => from.note.modified_s != state.version || state.edited_since,
        };
        let listed = match self.again {
            Again::Update => changed && state.edited_since,
            _ => state.edited_since,
        };
        if listed {
            self.counts.edited_in_kata.push(state.card);
        }
        let mut answers: Vec<ImportReview> = answers
            .into_iter()
            // Past the card's mark, or one it holds only as undone (decision 149).
            .filter(|r| r.at_ms > state.answers_to || state.undone.contains(&(r.key, r.at_ms)))
            .collect();
        let (new, converted, inline) = if take_fields {
            let Some(fields) = self.fields(from) else { return };
            keep_shown(&mut answers, &fields.new);
            (fields.new, fields.changes, fields.inline)
        } else if answers.is_empty() {
            return;
        } else {
            // Only the answers come in; the card's fields stay as they are.
            let new = NewCard {
                kind: from.kind,
                front: String::new(),
                back: String::new(),
                extra: String::new(),
                tags: Vec::new(),
            };
            (new, Changes::default(), Vec::new())
        };
        self.counts.new_answers += count(answers.len());
        let card = ImportCard {
            matched: Some(state.card),
            take_fields,
            // An edit made after this plan is kept too.
            keep_edits: self.again != Again::Replace,
            deck: Vec::new(),
            new,
            source: Some(source),
            added: None,
            suspended: false,
            reviews: answers,
        };
        self.push(card, from.t, converted, inline);
    }

    /// The note's fields as a card, or none (counted) when it has no front.
    fn fields(&mut self, from: &From) -> Option<Fields> {
        let From { note, t, kind, path } = from;
        let kind = *kind;
        let field_names = &self.package.types[&note.mid].fields;
        let hint = language_from_deck(path);
        let mut sides: [Vec<(&str, String)>; 3] = Default::default();
        let mut changes = Changes::default();
        let mut inline = Vec::new();
        for (i, side) in t.sides.iter().enumerate() {
            let slot = match side {
                Side::Front => 0,
                Side::Back => 1,
                Side::Extra => 2,
                Side::Out => continue,
            };
            let html = note.fields.get(i).map_or("", String::as_str);
            if html.trim().is_empty() {
                continue;
            }
            let options =
                ConvertOptions { media: &self.index.media, code_field: t.code[i], language_hint: hint };
            let (markdown, field_changes) = match self.package.source {
                SourceKind::Mochi => crate::convert::mochi::to_markdown(html, &options),
                SourceKind::Anki if t.markdown => markdown_as_written(html, &options, &mut inline),
                SourceKind::Anki => to_markdown_after(html, &options, &mut inline),
            };
            changes.add(field_changes);
            if !markdown.is_empty() {
                sides[slot].push((field_names.get(i).map_or("", String::as_str), markdown));
            }
        }
        let [front, back, extra] = sides.map(|parts| join(&parts));
        if front.is_empty() {
            self.skips.add(SkipWhy::EmptyFront, 1);
            return None;
        }
        let (back, extra) =
            if kind == CardKind::Cloze { (String::new(), join_two(back, extra)) } else { (back, extra) };
        if kind == CardKind::Cloze && prompt_keys(kind, &front).is_empty() {
            self.skips.add(SkipWhy::NoCloze, 1);
            return None;
        }
        Some(Fields { new: NewCard { kind, front, back, extra, tags: note.tags.clone() }, changes, inline })
    }

    fn push(&mut self, card: ImportCard, t: &Classified, mut changes: Changes, inline: Vec<Vec<u8>>) {
        let at = self.cards.len();
        for kind in examples_of(&changes) {
            example(&mut self.examples, kind, at);
        }
        if !t.stock {
            example(&mut self.examples, Example::Custom, at);
        }
        if t.styled {
            example(&mut self.examples, Example::Styled, at);
        }
        self.progress.answers += count(card.reviews.len());
        dedupe(&mut changes.linked);
        let images = changes.linked.clone();
        self.content.add(changes.once_a_card());
        self.cards.push(PlannedCard { card, images, inline });
    }

    /// Keeps a new card's answers, by prompt, to fold at the end.
    fn history(&mut self, path: &[String], answers: &[ImportReview]) {
        let mut by_prompt: BTreeMap<PromptKey, Vec<ReviewEntry>> = BTreeMap::new();
        for (seq, r) in (0_u64..).zip(answers) {
            by_prompt.entry(r.key).or_default().push(ReviewEntry {
                id: EventId { device: self.device, seq },
                grade: r.grade,
                reviewed_at_ms: r.at_ms.min(self.now_ms),
            });
        }
        self.histories.extend(by_prompt.into_values().map(|reviews| (path.to_vec(), reviews)));
    }

    fn finish(self) -> ImportPlan {
        let Planner {
            package,
            index,
            mut content,
            counts,
            matched_any,
            collections,
            decks,
            histories,
            skips,
            examples,
            mut progress,
            cards,
            now_ms,
            ..
        } = self;
        let mut due: HashMap<&[String], u32> = HashMap::new();
        for ((path, _), due_ms) in histories.iter().zip(due_times(&histories)) {
            let Some(due_ms) = due_ms else { continue };
            if due_ms <= now_ms {
                *due.entry(path).or_insert(0) += 1;
            }
            if due_ms <= now_ms - DAY_MS {
                progress.overdue += 1;
            }
        }
        let collection = collections.iter().max_by_key(|(id, n)| (**n, std::cmp::Reverse(**id))).map_or_else(
            || ImportCollection::New(package.name.clone()),
            |(id, _)| ImportCollection::Existing(*id),
        );
        dedupe(&mut content.missing);
        dedupe(&mut content.linked);
        let media = media(package, &content);
        let decks = decks
            .into_iter()
            .map(|(path, cards)| {
                let due = due.get(path.as_slice()).copied().unwrap_or(0);
                PlannedDeck { name: deck_name(&path), path, cards, due }
            })
            .collect();
        ImportPlan {
            source: match package.source {
                SourceKind::Anki => "Anki",
                SourceKind::Mochi => "Mochi",
            }
            .to_string(),
            collection,
            decks,
            types: types(package, index),
            content,
            examples,
            progress,
            media,
            again: matched_any.then_some(counts),
            skipped: skips.into_vec(),
            cards,
        }
    }
}

/// When each prompt falls due, as Kata works it out from its answers. The
/// folds are independent, so they're shared among the machine's cores: a
/// big deck's history is most of a plan's time.
fn due_times(histories: &[(Vec<String>, Vec<ReviewEntry>)]) -> Vec<Option<i64>> {
    let scheduler = Scheduler::new(DEFAULT_RETENTION).expect("the default retention is valid");
    let fold =
        |(_, reviews): &(Vec<String>, Vec<ReviewEntry>)| scheduler.fold(reviews).ok().and_then(|s| s.due_ms);
    let threads = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get).min(8);
    let share = histories.len().div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        let parts: Vec<_> = histories
            .chunks(share)
            .map(|part| scope.spawn(move || part.iter().map(fold).collect::<Vec<_>>()))
            .collect();
        parts.into_iter().flat_map(|part| part.join().expect("a fold never panics")).collect()
    })
}

/// A note's source id: the kind's prefix and the source's own note id. An
/// Anki guid is always prefixed, so `abc` and `anki:abc` stay apart; the
/// Mochi reader already writes its ids prefixed.
fn source_id(kind: SourceKind, guid: &str) -> String {
    let prefix = source_prefix(kind);
    match kind {
        SourceKind::Mochi if guid.starts_with(prefix) => guid.to_string(),
        _ => format!("{prefix}{guid}"),
    }
}

/// The Kata prompt a source card answers: its template number, by kind.
fn prompt_for(kind: CardKind, ord: u32) -> Option<PromptKey> {
    match (kind, ord) {
        (CardKind::Basic | CardKind::Typed | CardKind::Reversed, 0) => Some(PromptKey::Front),
        (CardKind::Reversed, 1) => Some(PromptKey::Back),
        (CardKind::Cloze, n) => n
            .checked_add(1)
            .and_then(|n| u16::try_from(n).ok())
            .and_then(NonZeroU16::new)
            .map(PromptKey::Cloze),
        _ => None,
    }
}

fn grade(g: u8) -> Option<Grade> {
    match g {
        1 => Some(Grade::Again),
        2 => Some(Grade::Hard),
        3 => Some(Grade::Good),
        4 => Some(Grade::Easy),
        _ => None,
    }
}

/// Drops answers to prompts the card won't have (a cloze since removed).
fn keep_shown(answers: &mut Vec<ImportReview>, card: &NewCard) {
    let keys: HashSet<PromptKey> = prompt_keys(card.kind, &card.front).into_iter().collect();
    answers.retain(|r| keys.contains(&r.key));
}

/// A side's fields: the first as it is, each after it under its name.
fn join(parts: &[(&str, String)]) -> String {
    let mut out = String::new();
    for (i, (name, markdown)) in parts.iter().enumerate() {
        if i > 0 {
            out.push_str("\n\n");
            if !name.is_empty() {
                let _ = write!(out, "**{}**\n\n", escape(name));
            }
        }
        out.push_str(markdown);
    }
    out
}

fn join_two(a: String, b: String) -> String {
    match (a.is_empty(), b.is_empty()) {
        (_, true) => a,
        (true, false) => b,
        (false, false) => format!("{a}\n\n{b}"),
    }
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn extension(name: &str) -> String {
    name.rsplit_once('.').map_or_else(String::new, |(_, ext)| ext.to_ascii_lowercase())
}

/// The images the cards show, and what can't be kept.
fn media(package: &Package, content: &Changes) -> MediaPlan {
    let mut plan = MediaPlan::default();
    for name in &content.linked {
        let size = package.media.get(name).map_or(0, |m| m.size);
        let ext = extension(name);
        if !IMAGES.contains(&ext.as_str()) {
            plan.not_kept.push((name.clone(), Why::NotAnImage));
        } else if size > IMAGE_BYTES {
            plan.not_kept.push((name.clone(), Why::TooLarge));
        } else if let Some(entry) = package.media.get(name) {
            plan.images += 1;
            plan.kept_bytes += size;
            plan.entries.insert(name.clone(), entry.entry.clone());
        }
    }
    for name in package.media.keys().filter(|n| SOUNDS.contains(&extension(n).as_str())) {
        plan.sounds += 1;
        plan.not_kept.push((name.clone(), Why::Sound));
    }
    plan.not_kept.extend(content.missing.iter().map(|n| (n.clone(), Why::Missing)));
    plan
}

/// The note types in use, most notes first.
fn types(package: &Package, index: &Index) -> Vec<PlannedType> {
    let mut notes: HashMap<i64, u32> = HashMap::new();
    for n in &package.notes {
        *notes.entry(n.mid).or_insert(0) += 1;
    }
    let mut out: Vec<PlannedType> = notes
        .into_iter()
        .filter_map(|(mid, n)| {
            let (t, c) = (package.types.get(&mid)?, index.types.get(&mid)?);
            Some(PlannedType {
                name: t.name.clone(),
                kind: c.kind,
                stock: c.stock,
                styled: c.styled,
                markdown: c.markdown,
                notes: n,
                fields: t.fields.iter().cloned().zip(c.sides.iter().copied()).collect(),
            })
        })
        .collect();
    out.sort_by(|a, b| b.notes.cmp(&a.notes).then_with(|| a.name.cmp(&b.name)));
    out
}
