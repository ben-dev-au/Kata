// SPDX-License-Identifier: AGPL-3.0-or-later
//! The plan for a package (Anki or Mochi): notes become cards, decks become
//! nested decks in the collections chosen for them, graded answers come with
//! their cards, and a file that matches cards already here comes in as the
//! person chose.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;

use kata_core::event::SourceMark;
use kata_core::ids::PromptKey;
use kata_core::model::{CardKind, Grade, NewCard};
use kata_core::prompts::prompt_keys;
use kata_core::store::{ImportCard, ImportReview, MAX_SOURCE_ID_BYTES, SourceState};

use super::choices::{Choices, Said, TextAs};
use super::classify::{Classified, PictureFields, classify};
use super::places::{Here, Places};
use super::settle::settled;
use super::shape::{Shape, join_two, prompt_for};
use super::table::{CardState, Filling, Row};
use super::{
    Again, AgainCounts, ImportPlan, Joins, MediaPlan, PlannedCard, PlannedDeck, PlannedType, Progress, Side,
    SkipWhy, Skips, Why, count, deck_name, dedupe, field_tags, source_prefix,
};
use crate::convert::escape::{encode_uri, escape};
use crate::convert::{
    Changes, ConvertOptions, language_from_deck, markdown_as_written, occlusion, shows_something,
    to_markdown_after,
};
use crate::package::{
    MediaEntry, Note, Package, SourceCard, SourceKind, SourceReview, SourceState as Learned,
};

/// Images Kata keeps, by extension, up to [`IMAGE_BYTES`].
const IMAGES: [&str; 6] = ["png", "jpg", "jpeg", "gif", "webp", "svg"];
const SOUNDS: [&str; 6] = ["mp3", "ogg", "wav", "m4a", "flac", "opus"];
const IMAGE_BYTES: u64 = 20 << 20;

/// The plan for `package`. `known` is the library's cards from this kind of
/// file, by source id (`Library::sources`), and `now_ms` the import's start.
#[must_use]
#[allow(clippy::implicit_hasher, reason = "the app's lookups use the standard hasher")]
pub fn build(
    package: &Package,
    known: &HashMap<String, SourceState>,
    choices: impl Into<Choices>,
    now_ms: i64,
) -> ImportPlan {
    let package = settled(package, known);
    build_with(&package, &Index::new(&package), known, &choices.into(), now_ms)
}

/// [`build`], with the package settled ([`super::settle`]) and its index made
/// before, for a file planned again as its choices change.
#[must_use]
#[allow(clippy::implicit_hasher, reason = "the app's lookups use the standard hasher")]
pub fn build_with(
    package: &Package,
    index: &Index,
    known: &HashMap<String, SourceState>,
    choices: &Choices,
    now_ms: i64,
) -> ImportPlan {
    let reader = Reader::new(package, index, known, choices);
    let mut plan = Planner::new(&reader, now_ms);
    for (at, read) in reader.read_all().into_iter().enumerate() {
        plan.note(at, read);
    }
    plan.skips.add(SkipWhy::TooLarge, count(package.skipped.len()));
    plan.finish()
}

/// A package's cards, answers and types, looked up by id.
pub struct Index {
    /// Each note's cards, by place in the package, first template first.
    cards: HashMap<i64, Vec<usize>>,
    answers: HashMap<i64, Vec<usize>>,
    types: HashMap<i64, Classified>,
    media: BTreeSet<String>,
}

impl Index {
    #[must_use]
    pub fn new(package: &Package) -> Self {
        let mut cards: HashMap<i64, Vec<usize>> = HashMap::new();
        for (at, c) in package.cards.iter().enumerate() {
            cards.entry(c.note).or_default().push(at);
        }
        for list in cards.values_mut() {
            list.sort_by_key(|&at| (package.cards[at].ord, package.cards[at].id));
        }
        let mut answers: HashMap<i64, Vec<usize>> = HashMap::new();
        for (at, r) in package.reviews.iter().enumerate() {
            answers.entry(r.card).or_default().push(at);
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

    fn cards<'p>(&self, package: &'p Package, note: i64) -> Vec<&'p SourceCard> {
        self.cards.get(&note).into_iter().flatten().map(|&at| &package.cards[at]).collect()
    }

    fn answers<'p>(&self, package: &'p Package, card: i64) -> impl Iterator<Item = &'p SourceReview> {
        self.answers.get(&card).into_iter().flatten().map(|&at| &package.reviews[at])
    }
}

/// The deck a note's card goes to: its cards may sit in several, and it
/// goes to its first's.
fn deck_of(package: &Package, cards: &[&SourceCard]) -> Vec<String> {
    let deck = cards.first().and_then(|c| package.decks.get(&c.deck));
    deck.cloned().unwrap_or_else(|| vec!["Default".to_string()])
}

/// Where each field of the type `mid` goes, as chosen, else as worked out:
/// first for all its notes, then for one that leaves with nothing to ask.
fn ways_of(index: &Index, choices: &Choices, mid: i64) -> Vec<Vec<Side>> {
    let Some(t) = index.types.get(&mid) else { return Vec::new() };
    let chosen = choices.fields.get(&mid.to_string());
    let as_chosen = |sides: &Vec<Side>| {
        let mut sides = sides.clone();
        for ((side, was), chosen) in sides.iter_mut().zip(&t.sides).zip(chosen.into_iter().flatten()) {
            // A picture card's picture and boxes are that and nothing else.
            if chosen != was && ![*was, *chosen].contains(&Side::Picture) {
                *side = *chosen;
            }
        }
        sides
    };
    [&t.sides].into_iter().chain(&t.instead).map(as_chosen).collect()
}

/// Reads `from`'s note with the first of `ways` that gives it a question and
/// an answer, or else a question, and says which that was: the first, with
/// why it can't come in, if none do.
fn read_as<'w>(
    package: &Package,
    index: &Index,
    from: &From,
    ways: &'w [Vec<Side>],
) -> (Result<Fields, SkipWhy>, Cow<'w, [Side]>) {
    let first = ways.first().map_or(&[][..], Vec::as_slice);
    let read = |sides: &[Side]| fields(package, index, &From { sides, ..*from });
    // A cloze is its own answer.
    let is_whole = |made: &Fields| made.new.kind == CardKind::Cloze || !made.new.back.is_empty();
    let shows = |i: usize| from.note.fields.get(i).is_some_and(|f| shows_something(f));
    let holds = |sides: &[Side], side: Side| (0..sides.len()).any(|i| sides[i] == side && shows(i));
    let mut best = (read(first), Cow::from(first));
    for sides in ways.iter().skip(1) {
        if !best.0.as_ref().map_or_else(|why| asks_nothing(*why), |made| !is_whole(made)) {
            return best;
        }
        // Reading a note is slow, so not one that can't come out better. A
        // cloze made another kind has its answer in its question.
        let is_told = || best.0.is_err() || from.is_cloze() || holds(sides, Side::Back);
        if !holds(sides, Side::Front) || !is_told() {
            continue;
        }
        let other = read(sides);
        if other.as_ref().is_ok_and(|made| best.0.is_err() || is_whole(made)) {
            best = (other, sides.into());
        }
    }
    // One asking with a sound, which Kata can't play, asks with the first of
    // its answers instead, if another is left to tell.
    let on = |side: Side| (0..first.len()).filter(move |&i| first[i] == side);
    let is_heard = || on(Side::Front).any(|i| from.note.fields.get(i).is_some_and(|f| f.contains("[sound:")));
    if from.kind == CardKind::Basic && best.0.as_ref().is_err_and(|why| asks_nothing(*why)) && is_heard() {
        for i in on(Side::Back).filter(|&i| shows(i)) {
            let mut sides = first.to_vec();
            sides[i] = Side::Front;
            let other = read(&sides);
            if other.as_ref().is_ok_and(is_whole) {
                return (other, sides.into());
            }
        }
    }
    best
}

fn asks_nothing(why: SkipWhy) -> bool {
    matches!(why, SkipWhy::EmptyFront | SkipWhy::NoCloze)
}

/// One card as the file and the choices make it, for its preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    pub new: NewCard,
    /// The file's images its fields link, by name.
    pub images: Vec<String>,
    /// Images written into its fields, linked as `inline:<n>`.
    pub inline: Vec<Vec<u8>>,
}

/// The card the note `at` makes with these choices.
///
/// # Errors
/// Why it can't be made into a card.
pub fn preview(package: &Package, index: &Index, choices: &Choices, at: usize) -> Result<Preview, SkipWhy> {
    let note = package.notes.get(at).ok_or(SkipWhy::NoCards)?;
    let t = index.types.get(&note.mid).ok_or(SkipWhy::NoCards)?;
    let cards = index.cards(package, note.id);
    let path = deck_of(package, &cards);
    let mut said = choices.at(&path);
    if let Some(row) = choices.cards.get(&source_id(package.source, &note.guid)) {
        said = said.then(row);
    }
    let from = From { note, t, kind: made_kind(t.kind, &cards), sides: &[], path: &path, said: &said };
    let mut fields = read_as(package, index, &from, &ways_of(index, choices, note.mid)).0?;
    dedupe(&mut fields.changes.linked);
    Ok(Preview { new: fields.new, images: fields.changes.linked, inline: fields.inline })
}

/// The kind a note's type makes: an optional reverse the note never made
/// stays one-sided.
fn made_kind(kind: CardKind, cards: &[&SourceCard]) -> CardKind {
    if kind == CardKind::Reversed && !cards.iter().any(|c| c.ord == 1) { CardKind::Basic } else { kind }
}

/// A note being planned: its type, the kind of card that makes, where its
/// fields go, its deck, and what the choices say of it.
#[derive(Clone, Copy)]
struct From<'n> {
    note: &'n Note,
    t: &'n Classified,
    kind: CardKind,
    sides: &'n [Side],
    path: &'n [String],
    said: &'n Said,
}

impl From<'_> {
    /// Whether its type is a cloze, whatever kind is made of it.
    fn is_cloze(&self) -> bool {
        self.kind == CardKind::Cloze
    }

    /// How its fields are read; none when the source has only one way.
    fn text(&self, source: SourceKind, chosen: Option<TextAs>) -> Option<TextAs> {
        let worked_out = if self.t.markdown { TextAs::Markdown } else { TextAs::Plain };
        (source == SourceKind::Anki).then(|| chosen.unwrap_or(worked_out))
    }
}

/// A note's fields as a Kata card, with what converting them changed.
struct Fields {
    new: NewCard,
    changes: Changes,
    inline: Vec<Vec<u8>>,
}

/// A note read, before the plan takes it.
struct Read<'a> {
    note: &'a Note,
    t: &'a Classified,
    id: String,
    kind: CardKind,
    sides: Cow<'a, [Side]>,
    cards: Vec<&'a SourceCard>,
    path: Vec<String>,
    said: Said,
    /// What the card here takes of it.
    take: Take,
    /// The questions it asks that the picture's card here doesn't.
    gains: Vec<PromptKey>,
    /// The card it makes, or why it can't; none when the plan won't write
    /// one, so its fields weren't read.
    fields: Option<Result<Fields, SkipWhy>>,
}

impl Read<'_> {
    fn from(&self) -> From<'_> {
        let Read { note, t, kind, sides, path, said, .. } = self;
        From { note, t, kind: *kind, sides, path, said }
    }
}

/// What a card takes of its note's fields.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Take {
    Nothing,
    /// The questions it lacks, whatever is chosen: a picture's parts are
    /// notes of their own, new to the library though their card isn't.
    Questions,
    Fields,
}

/// Reads the notes, which don't depend on one another, so they're shared
/// among the machine's cores: turning fields into Markdown is nearly all of
/// a plan's time, and a plan is made again at each choice.
struct Reader<'a> {
    package: &'a Package,
    index: &'a Index,
    known: &'a HashMap<String, SourceState>,
    choices: &'a Choices,
    /// Where each type's fields go, as [`ways_of`] says.
    ways: HashMap<i64, Vec<Vec<Side>>>,
    /// What each deck is told.
    said: HashMap<Vec<String>, Said>,
}

impl<'a> Reader<'a> {
    fn new(
        package: &'a Package,
        index: &'a Index,
        known: &'a HashMap<String, SourceState>,
        choices: &'a Choices,
    ) -> Self {
        let decks = package.decks.values().cloned().chain([deck_of(package, &[])]);
        Reader {
            package,
            index,
            known,
            choices,
            ways: index.types.keys().map(|&mid| (mid, ways_of(index, choices, mid))).collect(),
            said: decks.map(|path| (path.clone(), choices.at(&path))).collect(),
        }
    }

    fn read_all(&'a self) -> Vec<Result<Read<'a>, SkipWhy>> {
        let notes = &self.package.notes;
        let threads = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get).min(8);
        let share = notes.len().div_ceil(threads).max(64);
        std::thread::scope(|scope| {
            let parts: Vec<_> = notes
                .chunks(share)
                .map(|part| scope.spawn(move || part.iter().map(|note| self.read(note)).collect::<Vec<_>>()))
                .collect();
            parts
                .into_iter()
                .flat_map(|part| part.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
                .collect()
        })
    }

    fn read(&'a self, note: &'a Note) -> Result<Read<'a>, SkipWhy> {
        let t = self.index.types.get(&note.mid).ok_or(SkipWhy::NoCards)?;
        let cards = self.index.cards(self.package, note.id);
        if cards.is_empty() {
            return Err(SkipWhy::NoCards);
        }
        let id = source_id(self.package.source, &note.guid);
        if note.guid.is_empty() || id.len() > MAX_SOURCE_ID_BYTES {
            return Err(SkipWhy::BadId);
        }
        let path = deck_of(self.package, &cards);
        let deck = self.said.get(&path).cloned().unwrap_or_default();
        let said = match self.choices.cards.get(&id) {
            Some(row) => deck.then(row),
            None => deck,
        };
        let state = self.known.get(&id);
        let gains = state.map_or_else(Vec::new, |state| gains(note, state));
        let take = self.take(note, state, &gains);
        let kind = made_kind(t.kind, &cards);
        let ways = self.ways.get(&note.mid).map_or(&[][..], Vec::as_slice);
        let sides = ways.first().map_or(&[][..], Vec::as_slice).into();
        let mut read = Read { note, t, id, kind, sides, cards, path, said, take, gains, fields: None };
        if read.said.include && take != Take::Nothing {
            let (made, sides) = read_as(self.package, self.index, &read.from(), ways);
            (read.fields, read.sides) = (Some(made), sides);
        }
        Ok(read)
    }

    /// What the card here, if there is one, takes of the file's, as chosen.
    fn take(&self, note: &Note, state: Option<&SourceState>, gains: &[PromptKey]) -> Take {
        let all = match state {
            None => true,
            Some(state) if state.deleted => self.choices.restore,
            Some(state) => takes_fields(self.choices.again, note, state),
        };
        match state {
            _ if all => Take::Fields,
            Some(state) if takes_questions(state, gains) => Take::Questions,
            _ => Take::Nothing,
        }
    }
}

/// Whether a card here, not deleted, takes the file's version of `note`.
fn takes_fields(again: Again, note: &Note, state: &SourceState) -> bool {
    match again {
        Again::AddNewOnly => false,
        Again::Update => note.modified_s > state.version && !state.edited_since,
        // An older file never takes back what a newer one gave.
        Again::ReadAgain => note.modified_s >= state.version && !state.edited_since,
        // The file's version, older or newer, whenever the card holds another.
        Again::Replace => note.modified_s != state.version || state.edited_since,
    }
}

/// Whether a card here takes the questions it lacks: one edited here is
/// left as it is.
fn takes_questions(state: &SourceState, gains: &[PromptKey]) -> bool {
    !gains.is_empty() && !state.deleted && !state.edited_since
}

/// The questions a picture's note asks that its card here doesn't; none for
/// any other note, whose card is all of it.
fn gains(note: &Note, state: &SourceState) -> Vec<PromptKey> {
    if !is_joined(note) || state.kind != CardKind::Picture {
        return Vec::new();
    }
    let shapes = note.fields.first().map_or("", String::as_str);
    let mut asked = prompt_keys(CardKind::Picture, shapes);
    asked.retain(|key| !state.asks.contains(key));
    asked
}

/// Whether `note` was joined from a picture's own, one for each part.
fn is_joined(note: &Note) -> bool {
    note.guid.starts_with(occlusion::JOINED)
}

struct Planner<'a> {
    reader: &'a Reader<'a>,
    package: &'a Package,
    index: &'a Index,
    choices: &'a Choices,
    now_ms: i64,
    seen: HashSet<String>,
    skips: Skips,
    counts: AgainCounts,
    matched_any: bool,
    /// Where the matched cards are, for the new ones to join.
    here: Here,
    table: Filling,
    cards: Vec<PlannedCard>,
    content: Changes,
    progress: Progress,
    /// New cards by deck path.
    decks: BTreeMap<Vec<String>, u32>,
}

impl<'a> Planner<'a> {
    fn new(reader: &'a Reader<'a>, now_ms: i64) -> Self {
        Planner {
            reader,
            package: reader.package,
            index: reader.index,
            choices: reader.choices,
            now_ms,
            seen: HashSet::new(),
            skips: Skips::default(),
            counts: AgainCounts::default(),
            matched_any: false,
            here: Here::default(),
            table: Filling::default(),
            cards: Vec::new(),
            content: Changes::default(),
            progress: Progress::default(),
            decks: BTreeMap::new(),
        }
    }

    fn note(&mut self, at: usize, read: Result<Read<'a>, SkipWhy>) {
        let mut read = match read {
            Ok(read) => read,
            Err(why) => return self.skips.add(why, 1),
        };
        if !self.seen.insert(read.id.clone()) {
            return self.skips.add(SkipWhy::Repeat, 1);
        }
        let made = read.fields.take();
        let reader = self.reader;
        let from = read.from();
        let state = reader.known.get(&read.id);
        if let Some(state) = state {
            self.matched_any = true;
            self.here.add(&read.path, state);
        }
        let source = SourceMark { id: read.id.clone(), version: read.note.modified_s };
        let became = match state {
            _ if !read.said.include => {
                Made { state: standing(read.note, state, &read.gains), kind: None, written: false }
            }
            Some(state) if !state.deleted => self.matched(&from, &read, source, state, made),
            _ => {
                self.counts.deleted_in_kata += u32::from(state.is_some());
                match made {
                    Some(made) => self.new_card(&from, &read.cards, source, made),
                    None => Made { state: CardState::Deleted, kind: None, written: false },
                }
            }
        };
        let mut tags = read.note.tags.clone();
        tags.extend(tag_fields(self.package, &from));
        let takes = read.take == Take::Fields;
        let row = Row {
            key: read.id.clone(),
            note: at,
            source_type: Some(read.note.mid),
            kind: match state.filter(|_| !takes) {
                Some(state) => state.kind,
                None => became.kind.unwrap_or_else(|| likely_kind(&from)),
            },
            text: from.text(self.package.source, read.said.text.filter(|_| takes)),
            state: became.state,
            written: became.written,
            takes,
            here: state.filter(|state| !state.deleted),
            tags: &tags,
        };
        self.table.add(&read.path, &read.said, row);
    }

    /// The note's graded answers, each once, as Kata prompts' answers.
    fn answers(&self, cards: &[&SourceCard], kind: CardKind, cloze: bool) -> Vec<ImportReview> {
        let first = cards.first().map_or(0, |c| c.ord);
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for card in cards {
            let Some(key) = prompt_for(kind, card.ord, first, cloze) else { continue };
            for r in self.index.answers(self.package, card.id) {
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
        source: SourceMark,
        made: Result<Fields, SkipWhy>,
    ) -> Made {
        let fields = match made {
            Ok(fields) => fields,
            Err(why) => return self.skipped(why),
        };
        let kind = fields.new.kind;
        if kind == CardKind::Picture && !self.shows_picture(&fields) {
            return self.skipped(SkipWhy::ImageOcclusion);
        }
        let mut answers = self.answers(cards, kind, from.is_cloze());
        keep_shown(&mut answers, &fields.new);
        let added = (!answers.is_empty()).then(|| {
            let made = match self.package.source {
                SourceKind::Anki => from.note.id,
                SourceKind::Mochi => answers[0].at_ms,
            };
            made.min(answers[0].at_ms).min(self.now_ms)
        });
        let suspended = cards.iter().filter(|c| c.suspended).count();
        if suspended == cards.len() {
            self.progress.suspended += 1;
        } else if suspended > 0 {
            self.progress.partly_suspended += 1;
        }
        for c in cards.iter().filter(|c| !c.suspended) {
            match c.state {
                Learned::New => self.progress.new += 1,
                Learned::Review => self.progress.review += 1,
                Learned::Learning | Learned::Relearning => self.progress.learning += 1,
            }
        }
        *self.decks.entry(from.path.to_vec()).or_default() += 1;
        self.counts.added += 1;
        let card = ImportCard {
            matched: None,
            take_fields: true,
            keep_edits: false,
            // The deck's place is known once every note is read.
            deck: from.path.to_vec(),
            here: Vec::new(),
            new: fields.new,
            source: Some(source),
            added,
            suspended: suspended == cards.len(),
            reviews: answers,
        };
        self.push(card, Joins::Not, fields.changes, fields.inline);
        Made { state: CardState::New, kind: Some(kind), written: true }
    }

    /// Whether a picture card's picture is one the file holds and Kata keeps:
    /// without it the card asks about nothing.
    fn shows_picture(&self, fields: &Fields) -> bool {
        occlusion::picture_address(&fields.new.front).is_some_and(|address| {
            let named = |name: &&String| encode_uri(name) == address;
            address.starts_with("inline:")
                || fields
                    .changes
                    .linked
                    .iter()
                    .find(named)
                    .is_some_and(|name| kept(self.package, name).is_ok())
        })
    }

    fn skipped(&mut self, why: SkipWhy) -> Made {
        self.skips.add(why, 1);
        Made { state: CardState::Skipped(why), kind: None, written: false }
    }

    fn matched(
        &mut self,
        from: &From,
        read: &Read,
        mut source: SourceMark,
        state: &SourceState,
        fields: Option<Result<Fields, SkipWhy>>,
    ) -> Made {
        let Read { cards, take, gains, .. } = read;
        let stands = standing(from.note, Some(state), gains);
        let changed = stands == CardState::Changed;
        let mut made = Made { state: stands, kind: None, written: false };
        if changed {
            self.counts.changed += 1;
        } else {
            self.counts.same += 1;
        }
        // One known not to make a card is none to write.
        let makes = !matches!(fields, Some(Err(_)));
        let lacks = takes_questions(state, gains);
        let counted = |again| u32::from(makes && (lacks || takes_fields(again, from.note, state)));
        self.counts.to_update += counted(Again::Update);
        self.counts.to_replace += counted(Again::Replace);
        self.counts.to_read += counted(Again::ReadAgain);
        self.counts.to_add_to += counted(Again::AddNewOnly);
        if self.choices.again == Again::AddNewOnly && *take == Take::Nothing {
            return made;
        }
        let listed = match self.choices.again {
            Again::Update => changed && state.edited_since,
            _ => state.edited_since,
        };
        if listed && makes {
            self.counts.edited_in_kata.push(state.card);
        }
        let take_fields = fields.is_some();
        let (new, converted, inline, answers) = if let Some(fields) = fields {
            let mut fields = match fields {
                Ok(fields) => fields,
                Err(why) => return self.skipped(why),
            };
            if *take == Take::Questions {
                // The card keeps its own picture, question and version: all
                // that comes with the questions is told with the answer.
                let told = &fields.new.extra;
                fields.changes.linked.retain(|name| shows(told, name));
                fields.changes.missing.retain(|name| shows(told, name));
                if !told.contains("inline:") {
                    fields.inline.clear();
                }
                source.version = state.version;
            }
            let mut answers = state.to_take(&self.answers(cards, fields.new.kind, from.is_cloze()));
            keep_shown(&mut answers, &fields.new);
            (fields.new, fields.changes, fields.inline, answers)
        } else {
            let mut answers = state.to_take(&self.answers(cards, state.kind, from.is_cloze()));
            // An answer to what the card doesn't ask waits until it does.
            let is_asked = |r: &ImportReview| state.kind != CardKind::Picture || state.asks.contains(&r.key);
            answers.retain(is_asked);
            if answers.is_empty() {
                return made;
            }
            // Only the answers come in; the card's fields stay as they are.
            let new = NewCard {
                kind: state.kind,
                front: String::new(),
                back: String::new(),
                extra: String::new(),
                tags: Vec::new(),
            };
            (new, Changes::default(), Vec::new(), answers)
        };
        self.counts.new_answers += count(answers.len());
        made.kind = Some(new.kind);
        made.written = true;
        let card = ImportCard {
            matched: Some(state.card),
            take_fields,
            // An edit made after this plan is kept too.
            keep_edits: self.choices.again != Again::Replace || *take == Take::Questions,
            deck: Vec::new(),
            here: Vec::new(),
            new,
            source: Some(source),
            added: None,
            suspended: false,
            reviews: answers,
        };
        let joins = match take {
            Take::Questions => Joins::Questions,
            Take::Fields if is_joined(from.note) => Joins::Whole,
            _ => Joins::Not,
        };
        self.push(card, joins, converted, inline);
        made
    }

    fn push(&mut self, card: ImportCard, joins: Joins, mut changes: Changes, inline: Vec<Vec<u8>>) {
        self.progress.answers += count(card.reviews.len());
        dedupe(&mut changes.linked);
        dedupe(&mut changes.missing);
        let (images, missing) = (changes.linked.clone(), changes.missing.clone());
        self.content.add(changes.once_a_card());
        self.cards.push(PlannedCard { card, joins, into: None, images, missing, inline });
    }

    fn finish(self) -> ImportPlan {
        let Planner {
            package,
            index,
            mut content,
            counts,
            matched_any,
            here,
            table,
            choices,
            decks,
            skips,
            progress,
            mut cards,
            ..
        } = self;
        let mut places = Places::new(table.decks(), choices, &here);
        for planned in cards.iter_mut().filter(|p| p.card.matched.is_none()) {
            if let Some(place) = places.decks.get(&planned.card.deck) {
                planned.into = Some(place.into);
                planned.card.deck.clone_from(&place.path);
                planned.card.here.clone_from(&place.here);
            }
        }
        let table = table.finish(&mut places);
        dedupe(&mut content.missing);
        dedupe(&mut content.linked);
        let media = media(package, &content);
        let decks = decks
            .into_iter()
            .map(|(path, cards)| PlannedDeck { name: deck_name(&path), path, cards })
            .collect();
        ImportPlan {
            source: match package.source {
                SourceKind::Anki => "Anki",
                SourceKind::Mochi => "Mochi",
            }
            .to_string(),
            collections: places.collections,
            table,
            decks,
            types: types(package, index, choices),
            content,
            progress,
            media,
            again: matched_any.then_some(counts),
            skipped: skips.into_vec(),
            cards,
        }
    }
}

/// What became of a note.
struct Made {
    state: CardState,
    /// The kind of card written, or read far enough to know.
    kind: Option<CardKind>,
    written: bool,
}

/// How a note stands to the library, whatever is chosen.
fn standing(note: &Note, state: Option<&SourceState>, gains: &[PromptKey]) -> CardState {
    match state {
        None => CardState::New,
        Some(state) if state.deleted => CardState::Deleted,
        Some(state) if note.modified_s > state.version || !gains.is_empty() => CardState::Changed,
        Some(_) => CardState::Same,
    }
}

/// The kind a card that isn't written would be, without reading it all.
fn likely_kind(from: &From) -> CardKind {
    let has = |side: Side, held: fn(&str) -> bool| {
        from.sides.iter().zip(&from.note.fields).any(|(s, field)| *s == side && held(field))
    };
    let has_cloze = || has(Side::Front, |field| !prompt_keys(CardKind::Cloze, field).is_empty());
    match from.said.kind {
        _ if from.kind == CardKind::Picture => from.kind,
        Some(CardKind::Cloze) if !has_cloze() => from.kind,
        Some(CardKind::Reversed | CardKind::Typed)
            if !(has(Side::Back, shows_something) || from.is_cloze() && has_cloze()) =>
        {
            CardKind::Basic
        }
        Some(kind) => kind,
        None => from.kind,
    }
}

/// The tags in the note's fields taken for tags.
fn tag_fields(package: &Package, from: &From) -> Vec<String> {
    let names = &package.types[&from.note.mid].fields;
    let fields = from.sides.iter().zip(&from.note.fields).zip(names);
    fields
        .filter(|((side, _), _)| **side == Side::Tags)
        .flat_map(|((_, field), name)| field_tags(name, field))
        .collect()
}

/// The note's fields as a card, or why it can't be one.
fn fields(package: &Package, index: &Index, from: &From) -> Result<Fields, SkipWhy> {
    let From { note, t, kind, sides, path, said } = from;
    // A shape among ordinary clozes has no picture to lie on.
    let shaped = |(field, side): (&String, &Side)| *side == Side::Front && field.contains(occlusion::MARK);
    if t.kind == CardKind::Cloze && note.fields.iter().zip(*sides).any(shaped) {
        return Err(SkipWhy::ImageOcclusion);
    }
    let field_names = &package.types[&note.mid].fields;
    let hint = language_from_deck(path);
    let mut parts: [Vec<(&str, String)>; 3] = Default::default();
    let mut changes = Changes::default();
    let mut inline = Vec::new();
    for (i, side) in sides.iter().enumerate() {
        let slot = match side {
            Side::Front => 0,
            Side::Back => 1,
            Side::Extra => 2,
            Side::Picture | Side::Tags | Side::Out => continue,
        };
        let html = note.fields.get(i).map_or("", String::as_str);
        if html.trim().is_empty() {
            continue;
        }
        let options = ConvertOptions { media: &index.media, code_field: t.code[i], language_hint: hint };
        let text = from.text(package.source, from.said.text);
        let mut said = Vec::new();
        for html in html.split(occlusion::BETWEEN) {
            let (markdown, field_changes) = match (package.source, text) {
                (SourceKind::Mochi, _) => crate::convert::mochi::to_markdown(html, &options),
                (SourceKind::Anki, Some(TextAs::Markdown)) => {
                    markdown_as_written(html, &options, &mut inline)
                }
                (SourceKind::Anki, _) => to_markdown_after(html, &options, &mut inline),
            };
            changes.add(field_changes);
            // Two parts may say the same in other tags.
            if !markdown.is_empty() && !said.contains(&markdown) {
                said.push(markdown);
            }
        }
        if !said.is_empty() {
            parts[slot].push((field_names.get(i).map_or("", String::as_str), said.join("\n\n")));
        }
    }
    let [front, back, extra] = parts.map(|parts| join(&parts));
    let front = match t.picture {
        Some(at) => {
            let options = ConvertOptions { media: &index.media, code_field: false, language_hint: None };
            picture_front(note, at, front, &options, &mut changes, &mut inline)?
        }
        None => front,
    };
    let Shape { kind, front, back, extra } = Shape { kind: *kind, front, back, extra }.asked(said.kind)?;
    // What a note shows with a hidden part's answer is one thing: its extra.
    let (back, extra) = if matches!(kind, CardKind::Cloze | CardKind::Picture) {
        (String::new(), join_two(back, extra))
    } else {
        (back, extra)
    };
    let mut file = note.tags.clone();
    file.extend(tag_fields(package, from));
    let mut tags = said.tags.offered(&file);
    tags.retain(|t| !said.tags.leaves_out(t));
    Ok(Fields { new: NewCard { kind, front, back, extra, tags }, changes, inline })
}

/// An image occlusion note's front: its question, its picture and its
/// shapes. One whose picture or shapes can't be read whole is left out, as
/// the card would lack something the note asks.
fn picture_front(
    note: &Note,
    at: PictureFields,
    question: String,
    options: &ConvertOptions,
    changes: &mut Changes,
    inline: &mut Vec<Vec<u8>>,
) -> Result<String, SkipWhy> {
    let field = |i: usize| note.fields.get(i).map_or("", String::as_str);
    let boxes = occlusion::boxes(field(at.boxes)).ok_or(SkipWhy::ImageOcclusion)?;
    let image = field(at.image.ok_or(SkipWhy::ImageOcclusion)?);
    let (picture, picture_changes) = to_markdown_after(image, options, inline);
    changes.add(picture_changes);
    if !occlusion::is_picture(&picture) {
        return Err(SkipWhy::ImageOcclusion);
    }
    Ok(occlusion::Parts { question, picture, boxes }.front())
}

/// A note's source id: the kind's prefix and the source's own note id. An
/// Anki guid is always prefixed, so `abc` and `anki:abc` stay apart; the
/// Mochi reader already writes its ids prefixed.
pub(super) fn source_id(kind: SourceKind, guid: &str) -> String {
    let prefix = source_prefix(kind);
    match kind {
        SourceKind::Mochi if guid.starts_with(prefix) => guid.to_string(),
        _ => format!("{prefix}{guid}"),
    }
}

pub(super) fn grade(g: u8) -> Option<Grade> {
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

/// Whether `text` shows the picture `name`, as Markdown or as kept HTML.
fn shows(text: &str, name: &str) -> bool {
    let name = encode_uri(name);
    let is_linked = text.contains(&format!("]({name}"));
    is_linked || text.contains(&format!("src=\"{}\"", name.replace('&', "&amp;")))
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

fn extension(name: &str) -> String {
    name.rsplit_once('.').map_or_else(String::new, |(_, ext)| ext.to_ascii_lowercase())
}

/// The package's image `name`, by what the package says of it, or why it
/// can't be kept.
fn kept<'p>(package: &'p Package, name: &str) -> Result<&'p MediaEntry, Why> {
    if !IMAGES.contains(&extension(name).as_str()) {
        return Err(Why::NotAnImage);
    }
    match package.media.get(name) {
        Some(file) if file.size > IMAGE_BYTES => Err(Why::TooLarge),
        Some(file) => Ok(file),
        None => Err(Why::Missing),
    }
}

/// The images the cards show, and what can't be kept.
fn media(package: &Package, content: &Changes) -> MediaPlan {
    let mut plan = MediaPlan::default();
    for name in &content.linked {
        match kept(package, name) {
            Ok(file) => {
                plan.images += 1;
                plan.kept_bytes += file.size;
                plan.entries.insert(name.clone(), file.entry.clone());
            }
            Err(Why::Missing) => {}
            Err(why) => plan.not_kept.push((name.clone(), why)),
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
fn types(package: &Package, index: &Index, choices: &Choices) -> Vec<PlannedType> {
    let mut notes: HashMap<i64, u32> = HashMap::new();
    for n in &package.notes {
        *notes.entry(n.mid).or_insert(0) += 1;
    }
    let mut out: Vec<PlannedType> = notes
        .into_iter()
        .filter_map(|(mid, n)| {
            let (t, c) = (package.types.get(&mid)?, index.types.get(&mid)?);
            let sides = ways_of(index, choices, mid).swap_remove(0);
            Some(PlannedType {
                id: mid.to_string(),
                name: t.name.clone(),
                kind: c.kind,
                stock: c.stock,
                styled: c.styled,
                markdown: c.markdown,
                notes: n,
                fields: t.fields.iter().cloned().zip(sides).collect(),
            })
        })
        .collect();
    out.sort_by(|a, b| b.notes.cmp(&a.notes).then_with(|| a.name.cmp(&b.name)));
    out
}
