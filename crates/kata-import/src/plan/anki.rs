// SPDX-License-Identifier: AGPL-3.0-or-later
//! The plan for a package (Anki or Mochi): notes become cards, decks become
//! nested decks in the collections chosen for them, graded answers come with
//! their cards, and a file that matches cards already here comes in as the
//! person chose.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::num::NonZeroU16;

use kata_core::event::SourceMark;
use kata_core::ids::PromptKey;
use kata_core::model::{CardKind, Grade, NewCard};
use kata_core::prompts::prompt_keys;
use kata_core::store::media::is_image_name;
use kata_core::store::{ImportCard, ImportReview, MAX_SOURCE_ID_BYTES, SourceState};

use super::check::{Alone, Asking, Check, Fill, Held, How, Settle, Settled, Stands, lacks_answer};
use super::choices::{Choices, Said, TextAs};
use super::classify::{Classified, PictureFields, classify};
use super::place::{Askers, Holds, place, usual};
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
    /// Where each note's fields go before any choice, by its place in the
    /// package.
    placed: Vec<Vec<Side>>,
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
        let mut types: HashMap<i64, Classified> = package
            .types
            .iter()
            .map(|(id, t)| (*id, classify(t, notes_of.get(id).into_iter().flatten().copied())))
            .collect();
        let media: BTreeSet<String> = package.media.keys().cloned().collect();
        let place_of = |n: &Note| {
            types.get(&n.mid).map_or_else(Vec::new, |t| place(t, n, |i| held(package, &media, t, n, i)))
        };
        let placed: Vec<Vec<Side>> = shared_out(&package.notes, |_, n| place_of(n));
        let mut of_type: HashMap<i64, Vec<&Vec<Side>>> = HashMap::new();
        for (n, sides) in package.notes.iter().zip(&placed) {
            of_type.entry(n.mid).or_default().push(sides);
        }
        for (mid, placed) in of_type {
            if let (Some(t), Some(sides)) = (types.get_mut(&mid), usual(placed.into_iter())) {
                t.sides.clone_from(sides);
            }
        }
        Index { cards, answers, types, placed, media }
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

/// Where a note's fields go: where they were `placed`, but for each its type
/// is chosen another side for than it has in most of the type's notes.
fn as_chosen(t: &Classified, choices: &Choices, mid: i64, placed: &[Side]) -> Vec<Side> {
    let mut sides = placed.to_vec();
    let chosen = choices.fields.get(&mid.to_string());
    for ((side, usual), chosen) in sides.iter_mut().zip(&t.sides).zip(chosen.into_iter().flatten()) {
        // A picture card's picture and boxes are that and nothing else.
        if chosen != usual && ![*usual, *chosen].contains(&Side::Picture) {
            *side = *chosen;
        }
    }
    sides
}

/// One card as the file and the choices make it, for its preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    pub new: NewCard,
    /// Why it doesn't come in as it is: what it still lacks, or lacked when
    /// it was left out.
    pub lacks: Option<SkipWhy>,
    /// The file's images its fields link, by name.
    pub images: Vec<String>,
    /// Images written into its fields, linked as `inline:<n>`.
    pub inline: Vec<Vec<u8>>,
}

/// The card the note `at` makes with these choices. One that waits to be
/// settled is shown as far as it goes.
///
/// # Errors
/// Why it can't be made into a card.
pub fn preview(package: &Package, index: &Index, choices: &Choices, at: usize) -> Result<Preview, SkipWhy> {
    let note = package.notes.get(at).ok_or(SkipWhy::NoCards)?;
    let t = index.types.get(&note.mid).ok_or(SkipWhy::NoCards)?;
    let cards = index.cards(package, note.id);
    let path = deck_of(package, &cards);
    let id = source_id(package.source, &note.guid);
    let mut said = choices.at(&path);
    if let Some(row) = choices.cards.get(&id) {
        said = said.then(row);
    }
    let (said, _) = said.of_type(choices.types.get(&note.mid.to_string()));
    let placed = index.placed.get(at).map_or(&[][..], Vec::as_slice);
    let kind = made_kind(t.kind, &cards);
    let from = From { note, t, kind, placed, path: &path, said: &said, choices };
    let Settled { made, check, fill } = from.settled(package, index, &id);
    let mut lacks = check.filter(|c| c.stands != Stands::Kept).map(|c| c.why);
    let mut fields = match (made, lacks) {
        (Err(_), Some(why)) => {
            let whole = why == SkipWhy::ImageOcclusion;
            let mut how = How { whole, as_file: true, bare: false, fill };
            // Asked again, it shows as the file has it, if that lacks something.
            how.as_file = choices.alone(&id) == Some(&Settle::Asked)
                && self::fields(package, index, &from, &how).is_err();
            // One left out may have all it needs by now.
            lacks = if whole { lacks } else { self::fields(package, index, &from, &how).err() };
            // Given one side it lacked, it shows that while the other waits.
            how.bare = true;
            self::fields(package, index, &from, &how)?
        }
        (made, _) => made?,
    };
    dedupe(&mut fields.changes.linked);
    Ok(Preview { new: fields.new, lacks, images: fields.changes.linked, inline: fields.inline })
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
    /// Where its fields go before any choice.
    placed: &'n [Side],
    path: &'n [String],
    said: &'n Said,
    choices: &'n Choices,
}

impl From<'_> {
    /// Where its fields go, made as `how` says.
    fn sides(&self, how: &How) -> Vec<Side> {
        if how.as_file {
            self.placed.to_vec()
        } else {
            how.fill.placed(&as_chosen(self.t, self.choices, self.note.mid, self.placed))
        }
    }

    /// The card it makes as settled.
    fn settled(&self, package: &Package, index: &Index, id: &str) -> Settled<Fields> {
        let make = |how: &How| fields(package, index, self, how);
        if !self.choices.asks {
            return Settled::plain(make(&How::default()));
        }
        let type_id = self.note.mid.to_string();
        let is_mended = |alone: &Alone| self.is_mended(package, index, alone);
        Asking::new(self.choices, id, self.path, type_id, is_mended).settle(make)
    }

    /// Whether a field holds more than when the note was settled: one its
    /// type has gained since held nothing then.
    fn is_mended(&self, package: &Package, index: &Index, alone: &Alone) -> bool {
        let Some(held) = &alone.held else { return false };
        let was = held.iter().copied().chain(std::iter::repeat(Held::Nothing));
        fields_of(package, index, self.note).iter().zip(was).any(|(now, was)| now.held > was)
    }

    /// Whether its type is a cloze, whatever kind is made of it.
    fn is_cloze(&self) -> bool {
        self.kind == CardKind::Cloze
    }

    /// Whether each of its type's cards asks one part of it: one made another
    /// kind, or shown whole, takes the answers to its first part.
    fn is_by_part(&self) -> bool {
        matches!(self.kind, CardKind::Cloze | CardKind::Picture)
    }

    /// Which of `cards` ask what it does as a card of `kind` with its fields
    /// on `sides`.
    fn askers(
        &self,
        package: &Package,
        index: &Index,
        cards: &[&SourceCard],
        sides: &[Side],
        kind: CardKind,
    ) -> Askers {
        if self.is_by_part() {
            return Askers::only(cards.first().map_or(0, |c| c.ord));
        }
        let ords: Vec<u32> = cards.iter().map(|c| c.ord).collect();
        Askers::of(self.t, kind, &ords, sides, |i| held(package, &index.media, self.t, self.note, i))
    }

    /// How its fields are read; none when the source has only one way.
    fn text(&self, source: SourceKind, chosen: Option<TextAs>) -> Option<TextAs> {
        (source == SourceKind::Anki).then(|| chosen.unwrap_or_else(|| text_of(self.t)))
    }
}

/// A note's fields as a Kata card, with what converting them changed.
struct Fields {
    new: NewCard,
    changes: Changes,
    inline: Vec<Vec<u8>>,
    /// Whose answers it takes.
    askers: Askers,
}

/// A note read, before the plan takes it.
struct Read<'a> {
    note: &'a Note,
    t: &'a Classified,
    id: String,
    kind: CardKind,
    placed: &'a [Side],
    cards: Vec<&'a SourceCard>,
    path: Vec<String>,
    said: Said,
    choices: &'a Choices,
    /// Whether the choices bring it in, though it may lack something.
    included: bool,
    /// What it lacks, or did until it was settled.
    check: Option<Check>,
    /// What it was given for one side, still lacking the other.
    given: Option<Box<Fill>>,
    /// What the card here takes of it.
    take: Take,
    /// The questions it asks that the picture's card here doesn't.
    gains: Vec<PromptKey>,
    /// Whose answers the card here takes with its own fields kept; none when
    /// the file has no answer for it.
    here: Option<Askers>,
    /// The card it makes, or why it can't; none when the plan won't write
    /// one, so its fields weren't read.
    fields: Option<Result<Fields, SkipWhy>>,
}

impl Read<'_> {
    fn from(&self) -> From<'_> {
        let Read { note, t, kind, placed, path, said, choices, .. } = self;
        From { note, t, kind: *kind, placed, path, said, choices }
    }
}

/// What `of` makes of each of `notes` and its place, worked out on the
/// machine's cores at once: turning fields into Markdown is nearly all of a
/// plan's time.
fn shared_out<'n, N: Sync, T: Send>(notes: &'n [N], of: impl Fn(usize, &'n N) -> T + Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get).min(8);
    let share = notes.len().div_ceil(threads).max(64);
    let of = &of;
    std::thread::scope(|scope| {
        let parts: Vec<_> = notes
            .chunks(share)
            .enumerate()
            .map(|(part, notes)| {
                let made = move || notes.iter().enumerate().map(|(i, n)| of(part * share + i, n)).collect();
                scope.spawn(made)
            })
            .collect();
        parts
            .into_iter()
            .flat_map(|part| -> Vec<T> { part.join().unwrap_or_else(|e| std::panic::resume_unwind(e)) })
            .collect()
    })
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
            said: decks.map(|path| (path.clone(), choices.at(&path))).collect(),
        }
    }

    fn read_all(&'a self) -> Vec<Result<Read<'a>, SkipWhy>> {
        shared_out(&self.package.notes, |at, note| self.read(note, &self.index.placed[at]))
    }

    fn read(&'a self, note: &'a Note, placed: &'a [Side]) -> Result<Read<'a>, SkipWhy> {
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
        let own = self.choices.cards.get(&id);
        // A card unticked itself may be one that lacks something: it stays
        // listed as left out, unless its deck is too.
        let is_asked_in = self.choices.asks && deck.include;
        let said = own.map_or_else(|| deck.clone(), |row| deck.clone().then(row));
        let of_type = self.choices.types.get(&note.mid.to_string());
        let (said, is_out) = said.of_type(of_type);
        // Unticked itself in a deck that is in, it is the card that is out.
        let is_unticked = own.is_some_and(|row| row.include == Some(false));
        let is_out = if is_unticked { deck.of_type(of_type).1 } else { is_out };
        // One kept by itself comes in though its type is left out.
        let is_out = is_out && !matches!(self.choices.alone(&id), Some(Settle::Keep(_)));
        let state = self.known.get(&id);
        let gains = state.map_or_else(Vec::new, |state| gains(note, state));
        let take = self.take(note, state, &gains);
        let kind = made_kind(t.kind, &cards);
        let included = said.include && !is_out;
        let choices = self.choices;
        let (fields, check, given, here) = (None, None, None, None);
        let mut read = Read {
            note,
            t,
            id,
            kind,
            placed,
            cards,
            path,
            said,
            choices,
            included,
            check,
            given,
            take,
            gains,
            here,
            fields,
        };
        if take == Take::Nothing || is_out || !(included || is_asked_in) {
            read.here = state
                .filter(|state| included && self.has_answers_for(&read, state))
                .map(|state| self.askers_here(&read, state));
            return Ok(read);
        }
        let from = read.from();
        let settled = if take == Take::Fields {
            from.settled(self.package, self.index, &read.id)
        } else {
            Settled::plain(self::fields(self.package, self.index, &from, &How::default()))
        };
        read.given = settled.given();
        let Settled { made, check, .. } = settled;
        read.check = check;
        read.included &= check.is_none_or(|c| c.stands != Stands::Left);
        read.fields = read.included.then_some(made);
        Ok(read)
    }

    /// Whose answers a card here that keeps its own fields goes on taking.
    /// Its sides may be ones this file's note no longer makes, or a person's
    /// own, so they are told by the last answer it took: whose that was, and
    /// which side it was to. A card first given the answers to nothing but a
    /// sound changes to those of the card that asks its question.
    fn askers_here(&self, read: &Read, state: &SourceState) -> Askers {
        let from = read.from();
        let mut filed = from.askers(self.package, self.index, &read.cards, read.placed, state.kind);
        if from.is_by_part() {
            return filed;
        }
        let is_last = |r: &SourceReview| r.at_ms == state.answers_to && grade(r.grade).is_some();
        let gave = read.cards.iter().filter(|c| self.index.answers(self.package, c.id).any(is_last));
        let gave: Vec<u32> = gave.map(|c| c.ord).collect();
        if let Some(PromptKey::Cloze(blank)) = state.answered {
            filed.blank = blank;
        }
        if let Some(shows) = &state.shows {
            filed.blank = first_blank(state.kind, &shows[0]).unwrap_or(filed.blank);
            if let Some(made) = self.askers_made(read, state.kind, shows) {
                return Askers { blank: filed.blank, ..made };
            }
        }
        // The note may be another version of the one the card was made of, or
        // lack a picture that one had: then the first card is as likely.
        let is_same = read.note.modified_s == state.version;
        let first = Askers { blank: filed.blank, ..Askers::FIRST };
        let (Some(key), Some(&ord)) = (state.answered, gave.first()) else {
            let is_sure =
                filed.front == 0 || is_same && !self.first_asks(read, |held| held == Holds::LostPicture);
            return if is_sure { filed } else { first };
        };
        let is_back = key == PromptKey::Back;
        let was = if is_back { filed.back } else { Some(filed.front) };
        match ord {
            _ if was.is_some_and(|was| gave.contains(&was)) => filed,
            0 if !is_back => {
                let is_heard = !self.first_asks(read, |held| !matches!(held, Holds::Nothing | Holds::Sound));
                if is_same && is_heard { filed } else { first }
            }
            // Its front was given by a person: what its back asks isn't known.
            _ if !is_back && !self.gives_front(read) => Askers::only(ord),
            _ => filed.with(key, ord),
        }
    }

    /// Whose answers a card here of `kind` takes by what it `shows` in front
    /// and on its back. None when no field of the note asks its front.
    fn askers_made(&self, read: &Read, kind: CardKind, shows: &[String; 2]) -> Option<Askers> {
        // With the first card alone there is no other to follow.
        if read.cards.iter().all(|c| c.ord == 0) {
            return None;
        }
        let sides = self.sides_made(read, shows)?;
        Some(read.from().askers(self.package, self.index, &read.cards, &sides, kind))
    }

    /// Where the note's fields went on a card that `shows` this in front and
    /// on its back: as chosen now, as the file has them, turned round, or one
    /// field to each. Where its back was edited here, its front alone says.
    fn sides_made(&self, read: &Read, shows: &[String; 2]) -> Option<Vec<Side>> {
        let from = read.from();
        let [front, back] = shows.each_ref().map(|side| Stored::read(side));
        let made = |sides: &[Side]| {
            let (mut changes, mut inline) = (Changes::default(), Vec::new());
            texts(self.package, self.index, &from, sides, &mut changes, &mut inline)
        };
        let turned = read.placed.iter().map(|side| match side {
            Side::Front => Side::Back,
            Side::Back => Side::Front,
            other => *other,
        });
        let chosen = as_chosen(read.t, self.choices, read.note.mid, read.placed);
        let on = |front: usize, others: Side| {
            (0..read.placed.len()).map(|i| if i == front { Side::Front } else { others }).collect::<Vec<_>>()
        };
        let alone = || {
            let text = |i| {
                let [text, ..] = made(&on(i, Side::Out));
                text
            };
            (0..read.placed.len()).map(text).collect::<Vec<String>>()
        };
        let alone = std::cell::LazyCell::new(alone);
        let mut asking = Vec::new();
        for (sides, is_guess) in [(chosen, false), (read.placed.to_vec(), false), (turned.collect(), true)] {
            let [asks, tells, _] = made(&sides);
            // Another picture may be the one a card asks with.
            let is_other = |text: &String| *text != asks && front.is_of(text);
            if !front.is_of(&asks) || is_guess && alone.iter().any(is_other) {
                continue;
            }
            if back.is_of(&tells) {
                return Some(sides);
            }
            asking.push(sides);
        }
        // Fields that could each be the one only by their pictures' names
        // don't say which it was.
        let field = |side: &Stored, but: Option<usize>| {
            let mut fields = (0..alone.len()).filter(|&i| Some(i) != but && side.is_of(&alone[i]));
            let first = fields.next()?;
            fields.all(|i| alone[i] == alone[first]).then_some(first)
        };
        let asked = field(&front, None);
        if let Some(asked) = asked
            && let Some(told) = field(&back, Some(asked))
        {
            let mut sides = on(asked, Side::Out);
            sides[told] = Side::Back;
            return Some(sides);
        }
        // The file's own before what is chosen now, which may be since.
        let as_file = asking.iter().position(|sides| sides == read.placed).unwrap_or(0);
        let whole = (as_file < asking.len()).then(|| asking.swap_remove(as_file));
        // A card that asks any field besides may be asking what this one told.
        whole.or_else(|| asked.map(|asked| on(asked, Side::Back)))
    }

    /// Whether the first card's question has a field that gives a card what
    /// `is` says.
    fn first_asks(&self, read: &Read, is: impl Fn(Holds) -> bool) -> bool {
        read.t.asked.first().into_iter().flatten().any(|&i| is(self.held(read, i)))
    }

    /// Whether the note's own fields give its front something to show.
    fn gives_front(&self, read: &Read) -> bool {
        (0..read.placed.len()).any(|i| read.placed[i] == Side::Front && self.held(read, i).is_shown())
    }

    fn held(&self, read: &Read, i: usize) -> Holds {
        held(self.package, &self.index.media, read.t, read.note, i)
    }

    /// Whether the file has any answer a card here may take: one past its
    /// mark, or held only as undone. A picture card's come from several
    /// files, so its mark says too little.
    fn has_answers_for(&self, read: &Read, state: &SourceState) -> bool {
        let is_new = |r: &SourceReview| r.at_ms > state.answers_to;
        let any = |c: &&SourceCard| self.index.answers(self.package, c.id).any(is_new);
        state.kind == CardKind::Picture || !state.undone.is_empty() || read.cards.iter().any(any)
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

/// The number of the first blank `front` asks, on a cloze card.
fn first_blank(kind: CardKind, front: &str) -> Option<NonZeroU16> {
    let keys = (kind == CardKind::Cloze).then(|| prompt_keys(kind, front))?;
    let blanks =
        keys.into_iter().filter_map(|key| if let PromptKey::Cloze(n) = key { Some(n) } else { None });
    blanks.min()
}

/// A field as the library has it: its text up to its first picture, and after
/// each, as a picture goes by the name the library gave it.
struct Stored<'a> {
    first: &'a str,
    after: Vec<&'a str>,
}

impl<'a> Stored<'a> {
    fn read(field: &'a str) -> Self {
        let mut parts = Vec::new();
        let (mut from, mut at) = (0, 0);
        while let Some(start) = field[at..].find(STORED).map(|i| at + i) {
            at = start + STORED.len();
            let name =
                field[at..].split(|c: char| !(c.is_ascii_alphanumeric() || c == '.')).next().unwrap_or("");
            if is_image_name(name) {
                parts.push(&field[from..start]);
                at += name.len();
                from = at;
            }
        }
        parts.push(&field[from..]);
        let after = parts.split_off(1);
        Stored { first: parts[0], after }
    }

    /// Whether it was stored of the field `made`.
    fn is_of(&self, made: &str) -> bool {
        let Some(mut rest) = made.strip_prefix(self.first) else { return false };
        let Some((last, between)) = self.after.split_last() else { return rest.is_empty() };
        for part in between {
            let Some((name, after)) = rest.split_once(part) else { return false };
            if !is_one_name(name) {
                return false;
            }
            rest = after;
        }
        rest.strip_suffix(last).is_some_and(is_one_name)
    }
}

/// Whether `text`, where a picture's name is, is no more than that.
fn is_one_name(text: &str) -> bool {
    let ends = |c: char| c.is_whitespace() || matches!(c, '"' | '<' | '>');
    !text.is_empty() && !text.contains(ends) && !text.contains("](")
}

/// Before the name of a picture in the library.
const STORED: &str = "media/";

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
            _ if !read.included => {
                Made { state: standing(read.note, state, &read.gains), kind: None, written: false }
            }
            // It waits to be settled; one here stays as it is.
            _ if let Some(check) = read.check.filter(|c| c.stands == Stands::Asks) => {
                self.skips.add(check.why, 1);
                self.counts.deleted_in_kata += u32::from(state.is_some_and(|state| state.deleted));
                Made { state: standing(read.note, state, &read.gains), kind: None, written: false }
            }
            Some(state) if !state.deleted => self.matched(&from, &read, source, state, made),
            _ => {
                self.counts.deleted_in_kata += u32::from(state.is_some());
                match made {
                    Some(made) => self.new_card(&from, &read, source, made),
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
                // A picture that lost its hidden parts is a question with its picture.
                None if read.check.is_some_and(|c| c.why == SkipWhy::ImageOcclusion) => {
                    became.kind.unwrap_or(CardKind::Basic)
                }
                None => became.kind.unwrap_or_else(|| likely_kind(&from)),
            },
            text: from.text(self.package.source, read.said.text.filter(|_| takes)),
            state: became.state,
            written: became.written,
            takes,
            included: read.included,
            check: read.check,
            given: read.given.clone(),
            here: state.filter(|state| !state.deleted),
            tags: &tags,
        };
        self.table.add(&read.path, &read.said, row);
    }

    /// The note's graded answers, each once, as Kata prompts' answers.
    fn answers(&self, read: &Read, kind: CardKind, askers: Askers) -> Vec<ImportReview> {
        let by_part = read.from().is_by_part();
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for card in &read.cards {
            let Some(key) = prompt_for(kind, card.ord, askers, by_part) else { continue };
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
        read: &Read,
        source: SourceMark,
        made: Result<Fields, SkipWhy>,
    ) -> Made {
        let fields = match made {
            Ok(fields) => fields,
            Err(why) => return self.skipped(why),
        };
        let kind = fields.new.kind;
        if kind == CardKind::Picture && !shows_picture(self.package, &fields) {
            return self.skipped(SkipWhy::ImageOcclusion);
        }
        let cards = &read.cards;
        let mut answers = self.answers(read, kind, fields.askers);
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
        let Read { take, gains, .. } = read;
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
            let mut answers = state.to_take(&self.answers(read, fields.new.kind, fields.askers));
            keep_shown(&mut answers, &fields.new);
            (fields.new, fields.changes, fields.inline, answers)
        } else {
            let Some(askers) = read.here else { return made };
            let mut answers = state.to_take(&self.answers(read, state.kind, askers));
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

/// Whether a picture card's picture is one the file holds and Kata keeps:
/// without it the card asks about nothing.
fn shows_picture(package: &Package, fields: &Fields) -> bool {
    occlusion::picture_address(&fields.new.front).is_some_and(|address| {
        let named = |name: &&String| encode_uri(name) == address;
        let is_kept = |name: &String| kept(package, name).is_ok();
        address.starts_with("inline:") || fields.changes.linked.iter().find(named).is_some_and(is_kept)
    })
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
    let sides = from.sides(&How::default());
    let has = |side: Side, held: fn(&str) -> bool| {
        sides.iter().zip(&from.note.fields).any(|(s, field)| *s == side && held(field))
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
    let sides = from.sides(&How::default());
    let fields = sides.iter().zip(&from.note.fields).zip(names);
    fields
        .filter(|((side, _), _)| **side == Side::Tags)
        .flat_map(|((_, field), name)| field_tags(name, field))
        .collect()
}

/// How a type's fields are read, unless chosen.
fn text_of(t: &Classified) -> TextAs {
    if t.markdown { TextAs::Markdown } else { TextAs::Plain }
}

/// A field as Markdown, with what that changed.
fn converted(
    source: SourceKind,
    text: Option<TextAs>,
    field: &str,
    options: &ConvertOptions,
    inline: &mut Vec<Vec<u8>>,
) -> (String, Changes) {
    match (source, text) {
        (SourceKind::Mochi, _) => crate::convert::mochi::to_markdown(field, options),
        (SourceKind::Anki, Some(TextAs::Markdown)) => markdown_as_written(field, options, inline),
        (SourceKind::Anki, _) => to_markdown_after(field, options, inline),
    }
}

/// What field `i` of `note` gives a card, by what the card would show of it.
fn held(package: &Package, media: &BTreeSet<String>, t: &Classified, note: &Note, i: usize) -> Holds {
    let field = note.fields.get(i).map_or("", String::as_str);
    if let Some(plain) = Holds::of_plain(field) {
        return plain;
    }
    let code_field = t.code.get(i).is_some_and(|code| *code);
    let options = ConvertOptions { media, code_field, language_hint: None };
    let mut inline = Vec::new();
    let (markdown, changes) = converted(package.source, Some(text_of(t)), field, &options, &mut inline);
    let shows_picture = !inline.is_empty() || changes.linked.iter().any(|name| kept(package, name).is_ok());
    Holds::of(&markdown, &changes, shows_picture)
}

/// The front, back and extra a note's fields make, each on its side of `sides`.
fn texts(
    package: &Package,
    index: &Index,
    from: &From,
    sides: &[Side],
    changes: &mut Changes,
    inline: &mut Vec<Vec<u8>>,
) -> [String; 3] {
    let From { note, t, path, .. } = from;
    let field_names = &package.types[&note.mid].fields;
    let hint = language_from_deck(path);
    let mut parts: [Vec<(&str, String)>; 3] = Default::default();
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
            let (markdown, field_changes) = converted(package.source, text, html, &options, inline);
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
    parts.map(|parts| join(&parts))
}

/// The note's fields as a card made as `how` says, or why it can't be one.
fn fields(package: &Package, index: &Index, from: &From, how: &How) -> Result<Fields, SkipWhy> {
    let From { note, t, kind, said, choices, .. } = from;
    let mut sides = from.sides(how);
    // A shape among ordinary clozes has no picture to lie on.
    let shaped = |(field, side): (&String, &Side)| *side == Side::Front && field.contains(occlusion::MARK);
    if t.kind == CardKind::Cloze && note.fields.iter().zip(&sides).any(shaped) {
        if !how.whole {
            return Err(SkipWhy::ImageOcclusion);
        }
        let marked = sides.iter_mut().zip(&note.fields).filter(|(_, field)| field.contains(occlusion::MARK));
        marked.for_each(|(side, _)| *side = Side::Out);
    }
    let mut changes = Changes::default();
    let mut inline = Vec::new();
    let [front, back, extra] = texts(package, index, from, &sides, &mut changes, &mut inline);
    let mut or_words = |side, field: String| match how.fill.words(side) {
        Some(words) => {
            let text = from.text(package.source, said.text);
            written(package.source, text, words, &index.media, &mut inline)
        }
        None => field,
    };
    let (front, back) = (or_words(Side::Front, front), or_words(Side::Back, back));
    let front = match t.picture {
        Some(at) => {
            let options = ConvertOptions { media: &index.media, code_field: false, language_hint: None };
            picture_front(note, at, front, how.whole, &options, &mut changes, &mut inline)?
        }
        None => front,
    };
    let kind = if how.whole { CardKind::Basic } else { *kind };
    let shape = Shape { kind, front, back, extra }.answered(how);
    let Shape { kind, front, back, extra } = match shape.clone().asked(said.kind) {
        Ok(made) if !choices.asks || how.whole || !lacks_answer(made.kind, &made.back, &made.extra) => made,
        Ok(made) if how.bare => made,
        Ok(_) => return Err(SkipWhy::EmptyBack),
        Err(_) if how.bare => shape,
        Err(why) => return Err(why),
    };
    // What a note shows with a hidden part's answer is one thing: its extra,
    // or the answer itself where the picture shows whole.
    let (back, extra) = match kind {
        CardKind::Cloze | CardKind::Picture => (String::new(), join_two(back, extra)),
        _ if how.whole => (join_two(back, extra), String::new()),
        _ => (back, extra),
    };
    let mut file = note.tags.clone();
    file.extend(tag_fields(package, from));
    let mut tags = said.tags.offered(&file);
    tags.retain(|t| !said.tags.leaves_out(t));
    let mut askers = from.askers(package, index, &index.cards(package, note.id), &sides, kind);
    askers.blank = first_blank(kind, &front).unwrap_or(askers.blank);
    let fields = Fields { new: NewCard { kind, front, back, extra, tags }, changes, inline, askers };
    if how.whole && !shows_any_picture(package, &fields) {
        return Err(SkipWhy::ImageOcclusion);
    }
    Ok(fields)
}

/// One of a note's fields as it reads, for choosing between them.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct FieldText {
    /// Its words, each cloze blanked, cut short past [`FIELD_CHARS`].
    pub text: String,
    /// The first of the file's pictures it shows that Kata keeps, by name.
    pub picture: Option<String>,
    /// What it would give a card.
    pub held: Held,
}

/// The most characters of a field shown to choose by.
pub const FIELD_CHARS: usize = 400;

impl FieldText {
    /// A field of plain words, as a text file's columns are.
    #[must_use]
    pub fn of_words(words: &str) -> FieldText {
        let text: String = words.trim().chars().take(FIELD_CHARS).collect();
        let held = if text.is_empty() { Held::Nothing } else { Held::Words };
        FieldText { text, picture: None, held }
    }
}

/// Each field of the note `at`, as it reads. The shapes over a picture are
/// not words, so read as nothing.
#[must_use]
pub fn note_fields(package: &Package, index: &Index, at: usize) -> Vec<FieldText> {
    package.notes.get(at).map_or_else(Vec::new, |note| fields_of(package, index, note))
}

/// What each field of the notes `at` holds, in their order.
#[must_use]
pub fn notes_held(package: &Package, index: &Index, at: &[usize]) -> Vec<Vec<Held>> {
    shared_out(at, |_, &at| note_fields(package, index, at).iter().map(|field| field.held).collect())
}

fn fields_of(package: &Package, index: &Index, note: &Note) -> Vec<FieldText> {
    let Some(t) = index.types.get(&note.mid) else { return Vec::new() };
    let read = |(i, html): (usize, &String)| {
        if html.trim().is_empty() || html.contains(occlusion::MARK) {
            return FieldText::default();
        }
        let code_field = t.code.get(i).is_some_and(|code| *code);
        let options = ConvertOptions { media: &index.media, code_field, language_hint: None };
        let html = html.replace(occlusion::BETWEEN, "<br><br>");
        let (markdown, changes) =
            converted(package.source, Some(text_of(t)), &html, &options, &mut Vec::new());
        let words = kata_render::plain_text(&kata_render::blank_clozes(&markdown, false)).text;
        let held = if markdown.trim().is_empty() {
            Held::Nothing
        } else if prompt_keys(CardKind::Cloze, &markdown).is_empty() {
            Held::Words
        } else {
            Held::Cloze
        };
        FieldText {
            held,
            picture: changes.linked.into_iter().find(|name| kept(package, name).is_ok()),
            ..FieldText::of_words(&words)
        }
    };
    note.fields.iter().enumerate().map(read).collect()
}

/// Where the fields of the note `at` go, as chosen for its type.
#[must_use]
pub fn note_sides(package: &Package, index: &Index, choices: &Choices, at: usize) -> Vec<Side> {
    let found = package.notes.get(at).and_then(|note| Some((note, index.types.get(&note.mid)?)));
    let Some((note, t)) = found else { return Vec::new() };
    let placed = index.placed.get(at).map_or(&[][..], Vec::as_slice);
    let own = choices.alone(&source_id(package.source, &note.guid));
    if own == Some(&Settle::Asked) { placed.to_vec() } else { as_chosen(t, choices, note.mid, placed) }
}

/// Words written for a side, read as the card's fields are.
fn written(
    source: SourceKind,
    text: Option<TextAs>,
    words: &str,
    media: &BTreeSet<String>,
    inline: &mut Vec<Vec<u8>>,
) -> String {
    if text != Some(TextAs::Plain) {
        return words.trim().to_owned();
    }
    let html = words.trim().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let options = ConvertOptions { media, code_field: false, language_hint: None };
    converted(source, text, &html.replace('\n', "<br>"), &options, inline).0
}

/// Whether the front shows a picture the file holds and Kata keeps.
fn shows_any_picture(package: &Package, fields: &Fields) -> bool {
    let (front, linked) = (&fields.new.front, &fields.changes.linked);
    front.contains("](inline:") || linked.iter().any(|name| shows(front, name) && kept(package, name).is_ok())
}

/// An image occlusion note's front: its question, its picture and its
/// shapes. One whose picture or shapes can't be read whole is left out, as
/// the card would lack something the note asks, unless the `whole` picture
/// was chosen to show.
fn picture_front(
    note: &Note,
    at: PictureFields,
    question: String,
    whole: bool,
    options: &ConvertOptions,
    changes: &mut Changes,
    inline: &mut Vec<Vec<u8>>,
) -> Result<String, SkipWhy> {
    let field = |i: usize| note.fields.get(i).map_or("", String::as_str);
    let boxes = if whole { Some(Vec::new()) } else { occlusion::boxes(field(at.boxes)) };
    let boxes = boxes.ok_or(SkipWhy::ImageOcclusion)?;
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

/// How many answers and pictures `package` holds that Kata would keep,
/// whatever is chosen.
#[must_use]
pub fn in_file(package: &Package) -> (u32, u32) {
    let answers = package.reviews.iter().filter(|r| grade(r.grade).is_some()).count();
    let pictures = package.media.keys().filter(|name| kept(package, name).is_ok()).count();
    (count(answers), count(pictures))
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
            let id = mid.to_string();
            let sides = as_chosen(c, choices, mid, &c.sides);
            let said = Said::default().of_type(choices.types.get(&id)).0;
            let fills = |side| sides.contains(&side);
            let is_out = choices.types.get(&id).is_some_and(|said| said.out);
            let lacks = match c.kind {
                _ if is_out => None,
                CardKind::Picture => None,
                _ if !fills(Side::Front) => Some(Side::Front),
                CardKind::Cloze => None,
                _ => (!fills(Side::Back) && !fills(Side::Extra)).then_some(Side::Back),
            };
            Some(PlannedType {
                name: t.name.clone(),
                kind: said.kind.filter(|_| c.kind != CardKind::Picture).unwrap_or(c.kind),
                stock: c.stock,
                styled: c.styled,
                markdown: c.markdown,
                notes: n,
                usual: c.sides.clone(),
                out: is_out,
                lacks,
                shapes: c.picture.map(|at| at.boxes),
                fields: t.fields.iter().cloned().zip(sides).collect(),
                id,
            })
        })
        .collect();
    out.sort_by(|a, b| b.notes.cmp(&a.notes).then_with(|| a.name.cmp(&b.name)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_is_known_by_its_words_whatever_its_pictures_are_called() {
        let stored = |field: &str| {
            let named = field.replace('1', &format!("media/{}.png", "1a".repeat(32)));
            named.replace('2', &format!("media/{}.svg", "2b".repeat(32)))
        };
        let is_same = |made: &str, field: &str| Stored::read(&stored(field)).is_of(made);
        assert!(is_same("dog", "dog"));
        assert!(is_same("a ![](x%20(3).png \"A dog\") b", "a ![](1 \"A dog\") b"));
        assert!(is_same("![](x.png) and <img src=\"y.svg\">", "![](1) and <img src=\"2\">"));
        assert!(!is_same("dog", "cat"));
        assert!(!is_same("dog ![](x.png)", "cat ![](1)"));
        assert!(!is_same("![](x.png) dog", "![](1) cat"));
        assert!(!is_same("![](x.png) or ![](y.svg)", "![](1) and ![](2)"));
        // A picture is one name, never the words and pictures up to another.
        assert!(!is_same("![](x.png) or ![](y.svg)", "![](1)"));
        assert!(!is_same("![](x.png)![](y.svg)", "![](1)"));
        assert!(!is_same("<img src=\"x.png\" alt=\"y\">", "<img src=\"1\">"));
        assert!(!is_same("![](x.png \"A dog\")", "![](1)"));
        assert!(!is_same("![](x.png \"A dog\") and ![](y.svg)", "![](1) and ![](2)"));
        assert!(!is_same("![]() and ![](y.svg)", "![](1) and ![](2)"));
        // One name can't be both the words before a picture and those after.
        assert!(!is_same("![](", "![](1![]("));
        // A link to a file of someone's own is words like any other.
        assert!(!Stored::read("[a](media/c.png)").is_of("[a](media/b.png)"));
    }
}
