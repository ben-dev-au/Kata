// SPDX-License-Identifier: AGPL-3.0-or-later
//! Applying a confirmed plan: 500 cards at a time, each batch storing its
//! images and long fields first, links rewritten to the stored files, then
//! written whole with one `import_next`. The library is held for one file
//! or one batch at a time, never across the import, so the app stays
//! usable; Stop is read between files and between batches, and a stop
//! leaves whole batches only.

mod fit;
mod parts;
mod pictures;

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use kata_core::CoreError;
use kata_core::event::{EntityRef, MAX_FIELD_BYTES};
use kata_core::ids::CollectionId;
use kata_core::model::{CardKind, NewCard};
use kata_core::store::media::stored_as;
use kata_core::store::{
    FileDecks, ImportBatch, ImportCard, ImportCollection, Library, MEDIA_BYTES, PutBack, free_name,
};

use self::parts::{Here, Words};
use crate::convert::escape::encode_uri;
use crate::plan::{ImportPlan, Joins, PlannedCard, SkipWhy, Why};
use crate::{ImportError, PackageFiles};

/// Cards written in one batch, with their images and answers.
pub const BATCH: usize = 500;

/// Access to the library one step at a time. The app implements it over
/// its own write path; tests use a `Mutex<Library>`.
pub trait LibraryAccess {
    /// Runs `f` with the library held, and lets it go after.
    ///
    /// # Errors
    /// Whatever `f` returns.
    fn with<T>(&self, f: impl FnOnce(&mut Library) -> kata_core::Result<T>) -> kata_core::Result<T>;
}

impl LibraryAccess for Mutex<Library> {
    fn with<T>(&self, f: impl FnOnce(&mut Library) -> kata_core::Result<T>) -> kata_core::Result<T> {
        // A panic elsewhere while it was held left nothing half-written:
        // every write is one transaction.
        let mut lib = self.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        f(&mut lib)
    }
}

/// Which part of a batch is being written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Its images and long fields, stored.
    Media,
    /// Its cards, written.
    Cards,
}

/// How far an import has gone, in cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub done: u32,
    pub total: u32,
    pub stage: Stage,
}

/// What an import wrote.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ImportSummary {
    pub added: u32,
    pub updated: u32,
    /// Answers that came in.
    pub answers: u32,
    /// The collections new cards were sent to, none for no collection, each
    /// with its place in the plan's list, once: one made may have another name
    /// than it was asked by.
    pub collections: Vec<(usize, Option<CollectionId>)>,
    /// The collections the decks that took them are in as the import ends,
    /// none for no collection: a deck moved meanwhile takes its cards along.
    pub now_in: BTreeSet<Option<CollectionId>>,
    /// Answers dated after the import began, moved back to it.
    pub moved_from_future: u32,
    /// Media the plan listed, and any found unusable while storing.
    pub not_kept: Vec<(String, Why)>,
    /// Cards left out, by the plan or while writing (a cloze too long to
    /// cut, or a field too long even for a text file); not those left as an
    /// import before made them, or deleted since.
    pub skipped: Vec<(SkipWhy, u32)>,
    /// Cards written when Stop was pressed; none when the import finished.
    pub stopped_at: Option<u32>,
}

/// Writes `plan`'s cards in whole batches, reading images from `files`
/// (none for text). `progress` is called after each batch's media and
/// cards, with the library free.
///
/// # Errors
/// `Io` when the library can't be written; batches written before stay.
pub fn apply<L: LibraryAccess>(
    plan: &ImportPlan,
    files: Option<&mut PackageFiles>,
    library: &L,
    progress: &dyn Fn(Progress),
    stop: &AtomicBool,
) -> Result<ImportSummary, ImportError> {
    let total = u32::try_from(plan.cards.len()).unwrap_or(u32::MAX);
    let (started_ms, taken) =
        library.with(|lib| Ok((lib.now_ms(), lib.loose_decks_in_use()?))).map_err(core_error)?;
    let apart = apart(plan, &taken);
    let mut summary = ImportSummary { not_kept: plan.media.not_kept.clone(), ..ImportSummary::default() };
    let mut store = Store { plan, files, stored: HashMap::new(), library, stop };
    let mut collections = plan.collections.clone();
    let is_left_out = |why: SkipWhy| !matches!(why, SkipWhy::AlreadyHere | SkipWhy::DeletedHere);
    summary.skipped = plan.skipped.iter().copied().filter(|&(why, _)| is_left_out(why)).collect();
    let (mut skipped, mut left, mut bare) = (0, 0, 0);
    let mut done = 0_u32;
    let (mut to, mut decks) = (None, FileDecks::default());
    for (into, batch) in batches(plan) {
        if to.replace(into) != Some(into) {
            decks.next_collection();
        }
        if stop.load(Ordering::SeqCst) {
            summary.stopped_at = Some(done);
            break;
        }
        let mut cards = Vec::with_capacity(batch.len());
        let mut stopped = false;
        for planned in &batch {
            let mut ready = store.card(planned, &mut summary.not_kept)?;
            if let Ready::Card(card) | Ready::Left(card) = &mut ready
                && let Some(name) = made_new(plan, planned).and_then(|top| apart.get(top))
            {
                card.deck[0].clone_from(name);
            }
            match ready {
                Ready::Card(card) => cards.push(*card),
                Ready::Left(card) => {
                    left += 1;
                    cards.push(*card);
                }
                Ready::TooLarge => skipped += 1,
                Ready::NoPicture => bare += 1,
                Ready::Stopped => {
                    stopped = true;
                    break;
                }
            }
        }
        if stopped {
            summary.stopped_at = Some(done);
            break;
        }
        progress(Progress { done, total, stage: Stage::Media });
        if !cards.is_empty() {
            let collection = into.map_or(ImportCollection::Nowhere, |at| collections[at].clone());
            let batch = ImportBatch { collection, cards, started_ms };
            let report = library.with(|lib| lib.import_next(&batch, &mut decks)).map_err(core_error)?;
            if let Some(at) = into.filter(|_| report.collection.is_some() || report.added > 0) {
                collections[at] = report.collection.into();
                if !summary.collections.contains(&(at, report.collection)) {
                    summary.collections.push((at, report.collection));
                }
            }
            summary.added += report.added;
            summary.updated += report.updated;
            summary.answers += report.reviews;
            summary.moved_from_future += report.moved_from_future;
        }
        done += u32::try_from(batch.len()).unwrap_or(u32::MAX);
        progress(Progress { done, total, stage: Stage::Cards });
    }
    // The cards are in whether or not this can be read.
    summary.now_in = library.with(|lib| lib.import_went_to(&decks)).unwrap_or_default();
    for (why, more) in
        [(SkipWhy::TooLarge, skipped), (SkipWhy::ImageOcclusion, bare), (SkipWhy::Pictures, left)]
    {
        match summary.skipped.iter_mut().find(|(one, _)| *one == why) {
            Some((_, count)) => *count += more,
            None if more > 0 => summary.skipped.push((why, more)),
            None => {}
        }
    }
    Ok(summary)
}

/// The top deck a new card goes to in no collection, when none of the
/// file's cards were there as the plan was made.
fn made_new<'p>(plan: &ImportPlan, planned: &'p PlannedCard) -> Option<&'p str> {
    let is_nowhere = planned.into.is_none_or(|at| plan.collections[at] == ImportCollection::Nowhere);
    let is_new = planned.card.matched.is_none() && planned.card.here.is_empty();
    planned.card.deck.first().filter(|_| is_nowhere && is_new).map(String::as_str)
}

/// New names for the plan's new top decks in no collection that a deck here
/// has `taken` the name of since: that one holds other cards.
fn apart<'p>(plan: &'p ImportPlan, taken: &HashSet<String>) -> HashMap<&'p str, String> {
    let tops: HashSet<&str> =
        plan.cards.iter().filter_map(|c| c.card.deck.first()).map(String::as_str).collect();
    let new: HashSet<&str> = plan.cards.iter().filter_map(|planned| made_new(plan, planned)).collect();
    new.into_iter()
        .filter(|top| taken.contains(*top))
        .map(|top| (top, free_name(top, |name| taken.contains(name) || tops.contains(name))))
        .collect()
}

/// The plan's cards, up to [`BATCH`] at a time, each batch's new cards all
/// going to one collection (its place in the plan's list): those already
/// here first, then each collection's in turn, in the file's order.
fn batches(plan: &ImportPlan) -> impl Iterator<Item = (Option<usize>, Vec<&PlannedCard>)> {
    let mut by: BTreeMap<Option<usize>, Vec<&PlannedCard>> = BTreeMap::new();
    for card in &plan.cards {
        by.entry(card.into).or_default().push(card);
    }
    by.into_iter()
        .flat_map(|(into, cards)| cards.chunks(BATCH).map(|b| (into, b.to_vec())).collect::<Vec<_>>())
}

/// What a package's images would be stored as, by name; none for one that
/// can't be kept.
pub type StoredNames = HashMap<String, Option<String>>;

/// What writing `plan` puts back from Archived: collections first, then
/// decks, each once. The package is opened, with `open`, only when that
/// hangs on which pictures it holds; `names` keeps what each would be stored
/// as, so asking again of the same file reads none twice.
///
/// # Errors
/// Database errors.
pub fn puts_back(
    plan: &ImportPlan,
    open: impl FnOnce() -> Option<PackageFiles>,
    names: &mut StoredNames,
    lib: &Library,
) -> kata_core::Result<Vec<PutBack>> {
    let add = |back: &mut Vec<PutBack>, mut found: Vec<PutBack>| {
        found.retain(|f| !back.iter().any(|b| b.what == f.what));
        back.append(&mut found);
    };
    let mut back = Vec::new();
    // A card here that lacks a picture may be left as it is, and which words
    // one joined has already hangs on what its pictures are stored as.
    let is_unsure = |p: &&PlannedCard| {
        let is_joined = p.joins != Joins::Not && !(p.images.is_empty() && p.inline.is_empty());
        p.card.matched.is_some() && p.card.take_fields && (is_joined || !lacking(plan, p).is_empty())
    };
    let (unsure, sure): (Vec<&PlannedCard>, Vec<&PlannedCard>) = plan.cards.iter().partition(is_unsure);
    let mut by: BTreeMap<Option<usize>, Vec<Cow<'_, ImportCard>>> = BTreeMap::new();
    for planned in sure {
        by.entry(planned.into).or_default().push(as_stored(plan, planned, lib)?);
    }
    for (into, cards) in by {
        let collection = into.map_or(ImportCollection::Nowhere, |at| plan.collections[at].clone());
        add(&mut back, lib.import_puts_back(&collection, cards.iter().map(AsRef::as_ref))?);
    }
    let at_most = unsure
        .iter()
        .map(|planned| as_stored(plan, planned, lib))
        .collect::<kata_core::Result<Vec<Cow<'_, ImportCard>>>>()?;
    let nowhere = ImportCollection::Nowhere;
    let mut most = back.clone();
    add(&mut most, lib.import_puts_back(&nowhere, at_most.iter().map(AsRef::as_ref))?);
    if most.len() > back.len() {
        let mut files = open();
        for planned in unsure.chunks(BATCH) {
            let cards = planned
                .iter()
                .map(|planned| as_kept(plan, planned, files.as_mut(), names, lib))
                .collect::<kata_core::Result<Vec<_>>>()?;
            add(&mut back, lib.import_puts_back(&nowhere, &cards)?);
            if back.len() == most.len() {
                break;
            }
        }
    }
    back.sort_by_key(|b| !matches!(b.what, EntityRef::Collection(_)));
    Ok(back)
}

/// The pictures a card names and its file doesn't hold.
fn lacking<'p>(plan: &ImportPlan, planned: &'p PlannedCard) -> Vec<&'p String> {
    let gone = planned.images.iter().filter(|name| !plan.media.entries.contains_key(*name));
    planned.missing.iter().chain(gone).collect()
}

/// A card here that lacks a picture, as it would be written: `names` keeps
/// what each of the package's images would be stored as.
fn as_kept(
    plan: &ImportPlan,
    planned: &PlannedCard,
    mut files: Option<&mut PackageFiles>,
    names: &mut StoredNames,
    lib: &Library,
) -> kata_core::Result<ImportCard> {
    let mut card = planned.card.clone();
    let mut missing: Vec<String> = lacking(plan, planned).into_iter().cloned().collect();
    let mut links = HashMap::new();
    for name in planned.images.iter().filter(|name| plan.media.entries.contains_key(*name)) {
        // A file that couldn't be opened just now says nothing for next time.
        if let (false, Some(files)) = (names.contains_key(name), files.as_deref_mut()) {
            let bytes = files.media(&plan.media.entries[name], MEDIA_BYTES as u64).ok().flatten();
            names.insert(name.clone(), bytes.and_then(|bytes| stored_as(&bytes)));
        }
        if let Some(Some(link)) = names.get(name) {
            links.insert(encode_uri(name), link.clone());
        } else {
            missing.push(name.clone());
        }
    }
    for (i, bytes) in planned.inline.iter().enumerate() {
        links.extend(stored_as(bytes).map(|link| (format!("inline:{i}"), link)));
    }
    for field in fields_mut(&mut card.new) {
        relink(field, &links, &HashSet::new());
    }
    if let Some(id) = card.matched {
        let here = Here::read(lib, id, planned.joins)?;
        card.take_fields = become_one(&mut card.new, here.as_ref(), planned.joins, &missing, &links);
    }
    shorten(&mut card.new);
    Ok(card)
}

/// Keeps a field too long for a card apart, under a name standing in for
/// the file's.
fn shorten(card: &mut NewCard) {
    for field in fields_mut(card) {
        if field.len() > MAX_FIELD_BYTES {
            *field = kept_apart(field, &stand_in(0, "txt"));
        }
    }
}

/// A name standing in for a file not stored yet.
fn stand_in(n: usize, ext: &str) -> String {
    format!("media/{n:064}.{ext}")
}

/// A card already here as it would be written, with names standing in for
/// the files not stored yet.
fn as_stored<'p>(
    plan: &ImportPlan,
    planned: &'p PlannedCard,
    lib: &Library,
) -> kata_core::Result<Cow<'p, ImportCard>> {
    let card = &planned.card;
    let long = [&card.new.front, &card.new.back, &card.new.extra].iter().any(|f| f.len() > MAX_FIELD_BYTES);
    let pictures = !planned.images.is_empty() || !planned.inline.is_empty();
    let joins = planned.joins != Joins::Not;
    let Some(id) = card.matched.filter(|_| card.take_fields && (pictures || long || joins)) else {
        return Ok(Cow::Borrowed(card));
    };
    let kept = planned.images.iter().filter(|name| plan.media.entries.contains_key(*name));
    let inline = (0..planned.inline.len()).map(|i| format!("inline:{i}"));
    let names = kept.map(|name| encode_uri(name)).chain(inline).enumerate();
    let links = names.map(|(n, name)| (name, stand_in(n, "png"))).collect();
    let mut card = card.clone();
    for field in fields_mut(&mut card.new) {
        relink(field, &links, &HashSet::new());
    }
    if joins && let Some(here) = Here::read(lib, id, planned.joins)? {
        become_one(&mut card.new, Some(&here), planned.joins, &[], &links);
    }
    shorten(&mut card.new);
    Ok(Cow::Owned(card))
}

/// Makes `new` what the card `here` becomes, with the pictures here for those
/// `missing` from the file, and those the file has, by name in `links`, where
/// the card names one it never held. False when the card is best left as it is.
fn become_one(
    new: &mut NewCard,
    here: Option<&Here>,
    joins: Joins,
    missing: &[String],
    links: &HashMap<String, String>,
) -> bool {
    let words = here.map_or(Words::Given, |here| parts::join(new, &here.card, joins));
    // Among the words of other parts, those by a picture don't say which it
    // is: they are joined as they are, and only the rest is told here.
    let apart = (words == Words::Both).then(|| std::mem::take(&mut new.extra));
    let told =
        missing.is_empty() || pictures::keep(new, here.map(|here| &here.card), missing, apart.is_some());
    new.extra = apart.unwrap_or_else(|| std::mem::take(&mut new.extra));
    if !told {
        return false;
    }
    here.is_none_or(|here| {
        here.join_words(new, words, links);
        !here.loses_picture(new)
    })
}

/// The fields that hold text.
fn fields_mut(card: &mut NewCard) -> [&mut String; 3] {
    [&mut card.front, &mut card.back, &mut card.extra]
}

/// What a card shows of a field too long for it, kept whole at `link`.
fn kept_apart(field: &str, link: &str) -> String {
    format!("{}\n\n{KEPT_APART}{link})", fit::opening(field)).trim_start().to_string()
}

/// Before the address of the text file a field's whole is kept in.
const KEPT_APART: &str = "[Show all](";

/// A card made ready to write, or why not.
enum Ready {
    Card(Box<ImportCard>),
    /// One here left as it is, but for its answers: which of its pictures
    /// go where can't be told.
    Left(Box<ImportCard>),
    /// A cloze whose text can't be cut without losing a cloze, or a field
    /// past what a text file holds.
    TooLarge,
    /// A new picture card whose picture couldn't be stored.
    NoPicture,
    Stopped,
}

/// Stores a batch's files, each once per import.
struct Store<'a, L> {
    plan: &'a ImportPlan,
    files: Option<&'a mut PackageFiles>,
    /// Package image names already stored, and the link each became.
    stored: HashMap<String, Option<String>>,
    library: &'a L,
    stop: &'a AtomicBool,
}

impl<L: LibraryAccess> Store<'_, L> {
    /// The card with its images stored and linked, and long fields kept
    /// as text files.
    fn card(
        &mut self,
        planned: &PlannedCard,
        not_kept: &mut Vec<(String, Why)>,
    ) -> Result<Ready, ImportError> {
        let mut card = planned.card.clone();
        let mut links = HashMap::new();
        let mut missing = planned.missing.clone();
        for name in &planned.images {
            if self.stop.load(Ordering::SeqCst) {
                return Ok(Ready::Stopped);
            }
            if let Some(link) = self.image(name, not_kept)? {
                links.insert(encode_uri(name), link);
            } else {
                missing.push(name.clone());
            }
        }
        let mut dropped = HashSet::new();
        for (i, bytes) in planned.inline.iter().enumerate() {
            if self.stop.load(Ordering::SeqCst) {
                return Ok(Ready::Stopped);
            }
            match self.library.with(|lib| lib.add_media(bytes)) {
                Ok(link) => {
                    links.insert(format!("inline:{i}"), link);
                }
                Err(e @ (CoreError::InvalidInput(_) | CoreError::FieldTooLarge { .. })) => {
                    dropped.insert(i);
                    let why =
                        if matches!(e, CoreError::InvalidInput(_)) { Why::NotAnImage } else { Why::TooLarge };
                    not_kept.push((written_in(&planned.card.new), why));
                }
                Err(e) => return Err(core_error(e)),
            }
        }
        for field in [&mut card.new.front, &mut card.new.back, &mut card.new.extra] {
            relink(field, &links, &dropped);
        }
        let is_bare = card.new.kind == CardKind::Picture && !parts::has_picture(&card.new.front);
        let is_joined = planned.joins != Joins::Not || !missing.is_empty() || is_bare;
        if let Some(id) = card.matched.filter(|_| card.take_fields && is_joined) {
            let here = self.library.with(|lib| Here::read(lib, id, planned.joins)).map_err(core_error)?;
            card.take_fields = become_one(&mut card.new, here.as_ref(), planned.joins, &missing, &links);
        }
        if card.matched.is_none() && is_bare {
            return Ok(Ready::NoPicture);
        }
        // Cut short, a cloze or a picture card would ask less than it did.
        let whole = matches!(card.new.kind, CardKind::Cloze | CardKind::Picture);
        if whole && card.new.front.len() > MAX_FIELD_BYTES
            || [&card.new.front, &card.new.back, &card.new.extra].iter().any(|f| f.len() > MEDIA_BYTES)
        {
            return Ok(Ready::TooLarge);
        }
        for field in [&mut card.new.front, &mut card.new.back, &mut card.new.extra] {
            if field.len() > MAX_FIELD_BYTES {
                if self.stop.load(Ordering::SeqCst) {
                    return Ok(Ready::Stopped);
                }
                let link = match self.library.with(|lib| lib.add_text(field)) {
                    Ok(link) => link,
                    Err(CoreError::FieldTooLarge { .. }) => return Ok(Ready::TooLarge),
                    Err(e) => return Err(core_error(e)),
                };
                *field = kept_apart(field, &link);
            }
        }
        let left = planned.card.take_fields && !card.take_fields;
        Ok(if left { Ready::Left(Box::new(card)) } else { Ready::Card(Box::new(card)) })
    }

    /// The link to the package image `name`, stored on first use; none,
    /// and listed, when it can't be kept.
    fn image(
        &mut self,
        name: &str,
        not_kept: &mut Vec<(String, Why)>,
    ) -> Result<Option<String>, ImportError> {
        if let Some(link) = self.stored.get(name) {
            return Ok(link.clone());
        }
        let Some(entry) = self.plan.media.entries.get(name) else {
            // Listed by the plan already.
            return Ok(None);
        };
        let link = match self.read_and_store(entry)? {
            Ok(link) => Some(link),
            Err(why) => {
                not_kept.push((name.to_string(), why));
                None
            }
        };
        self.stored.insert(name.to_string(), link.clone());
        Ok(link)
    }
}

impl<L: LibraryAccess> Store<'_, L> {
    /// Reads a package image and stores it: its link, or why it can't be
    /// kept. An error ends the import.
    fn read_and_store(&mut self, entry: &str) -> Result<Result<String, Why>, ImportError> {
        let read = match self.files.as_deref_mut() {
            Some(files) => files.media(entry, MEDIA_BYTES as u64),
            None => Ok(None),
        };
        let bytes = match read {
            Ok(Some(bytes)) => bytes,
            Ok(None) | Err(ImportError::Damaged(_)) => return Ok(Err(Why::Missing)),
            Err(ImportError::TooLarge { .. }) => return Ok(Err(Why::TooLarge)),
            Err(e) => return Err(e),
        };
        match self.library.with(|lib| lib.add_media(&bytes)) {
            Ok(link) => Ok(Ok(link)),
            Err(CoreError::InvalidInput(_)) => Ok(Err(Why::NotAnImage)),
            Err(CoreError::FieldTooLarge { .. }) => Ok(Err(Why::TooLarge)),
            Err(e) => Err(core_error(e)),
        }
    }
}

/// What a picture with no file of its own is listed as: by its card's first
/// words.
fn written_in(card: &NewCard) -> String {
    let first = |field: &String| {
        let marked = |word: &&str| ["![", "](", "src=", "<"].iter().any(|mark| word.contains(mark));
        let words: Vec<&str> = field.split_whitespace().filter(|word| !marked(word)).take(8).collect();
        (!words.is_empty()).then(|| words.join(" ").chars().take(60).collect::<String>())
    };
    match [&card.front, &card.back, &card.extra].into_iter().find_map(first) {
        Some(words) => format!("a picture written into the card “{words}”"),
        None => "a picture written into a card".to_string(),
    }
}

/// Points a field converted from HTML at images stored for it, as the
/// import does: `stored` maps an image's name, as the field named it, to
/// its stored file; `inline[n]` is where the field's `n`th written-in image
/// went, `None` leaving it out.
pub fn link_images<S: std::hash::BuildHasher>(
    field: &mut String,
    stored: &HashMap<String, String, S>,
    inline: &[Option<String>],
) {
    let mut links: HashMap<String, String> =
        stored.iter().map(|(name, link)| (encode_uri(name), link.clone())).collect();
    let mut dropped = HashSet::new();
    for (n, link) in inline.iter().enumerate() {
        match link {
            Some(link) => {
                links.insert(format!("inline:{n}"), link.clone());
            }
            None => {
                dropped.insert(n);
            }
        }
    }
    relink(field, &links, &dropped);
}

/// Points a field's image links at the stored files, in one pass for its
/// Markdown links and one for kept HTML's sources, and leaves out the
/// written-in images that couldn't be kept. `links` maps a link's target
/// as written (an encoded name, or `inline:<n>`) to the stored file's.
fn relink(field: &mut String, links: &HashMap<String, String>, dropped: &HashSet<usize>) {
    let gone = |target: &str| {
        target.strip_prefix("inline:").and_then(|n| n.parse().ok()).is_some_and(|n| dropped.contains(&n))
    };
    // A file's name is at most 255 bytes, 765 once encoded: a longer one
    // isn't paired, so no name makes the pairing slow.
    let bracketed = links
        .keys()
        .filter(|k| k.contains('(') && k.len() <= LONGEST_NAME)
        .map(String::len)
        .max()
        .map(|longest| Bracketed { longest, links });
    if field.contains("](") {
        *field = rewrite(field, "](", ')', bracketed.as_ref(), |out, target| {
            if gone(target) {
                // The whole `![alt](..)` goes.
                if let Some(start) = out.rfind("![") {
                    out.truncate(start);
                }
                return Rewrite::Drop;
            }
            // A title after the name (`name "Title"`) stays as it is.
            let name = name_of(target);
            let title = &target[name.len()..];
            links.get(name).map_or(Rewrite::Keep, |to| Rewrite::To(format!("{to}{title}")))
        });
    }
    if field.contains("src=\"") {
        *field = rewrite(field, "src=\"", '"', None, |out, target| {
            let target = target.replace("&#x27;", "'").replace("&#39;", "'").replace("&amp;", "&");
            if gone(&target) {
                // The whole `<img ..>` goes.
                if let Some(start) = out.rfind('<') {
                    out.truncate(start);
                }
                return Rewrite::DropTag;
            }
            links.get(&target).map_or(Rewrite::Keep, |to| Rewrite::To(to.clone()))
        });
    }
}

enum Rewrite {
    Keep,
    To(String),
    /// Leave out the target and its closing mark.
    Drop,
    /// Leave out the rest of the tag too, to its `>`.
    DropTag,
}

/// `text` with each target between `open` and `end` passed through `each`,
/// which sees what's written so far.
fn rewrite(
    text: &str,
    open: &str,
    end: char,
    bracketed: Option<&Bracketed<'_>>,
    mut each: impl FnMut(&mut String, &str) -> Rewrite,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(start) = text[at..].find(open).map(|i| at + i + open.len()) {
        let Some(stop) = closing(&text[start..], end, bracketed).map(|i| start + i) else { break };
        out.push_str(&text[at..start]);
        match each(&mut out, &text[start..stop]) {
            Rewrite::Keep => {
                out.push_str(&text[start..=stop]);
                at = stop + 1;
            }
            Rewrite::To(to) => {
                out.push_str(&to);
                out.push(end);
                at = stop + 1;
            }
            Rewrite::Drop => at = stop + 1,
            Rewrite::DropTag => at = text[stop..].find('>').map_or(text.len(), |i| stop + i + 1),
        }
    }
    out.push_str(&text[at..]);
    out
}

/// The longest encoded file name whose brackets are paired.
const LONGEST_NAME: usize = 768;

/// The stored names holding a bracket, and the longest one's length.
struct Bracketed<'a> {
    longest: usize,
    links: &'a HashMap<String, String>,
}

/// Where `end` closes a target in `text`. A Markdown link's target may
/// hold brackets in balanced pairs (`a (1).png`), so its `)` is the one
/// that closes them all when that names a stored file; otherwise
/// (`a(.png`) the first `)`. Brackets are paired only when a stored name
/// holds one, and only as far as the longest such name, so a field is
/// read once in all.
fn closing(text: &str, end: char, bracketed: Option<&Bracketed<'_>>) -> Option<usize> {
    let Some(bracketed) = bracketed.filter(|_| end == ')') else {
        return text.find(end);
    };
    let mut depth = 0usize;
    for (i, c) in text.char_indices().take_while(|&(i, _)| i <= bracketed.longest) {
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => {
                if bracketed.links.contains_key(name_of(&text[..i])) {
                    return Some(i);
                }
                break;
            }
            ')' => depth -= 1,
            _ => {}
        }
    }
    text.find(end)
}

/// A link target's name, without the title after it (`name "Title"`).
fn name_of(target: &str) -> &str {
    target.split_at(target.find([' ', '\t']).unwrap_or(target.len())).0
}

/// A library failure as the import reports it.
fn core_error(e: CoreError) -> ImportError {
    match e {
        CoreError::Io(io) => ImportError::Io(io),
        other => ImportError::Library(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use super::*;

    fn links() -> HashMap<String, String> {
        [
            ("heart.png", "media/aa.png"),
            ("a%20b.png", "media/bb.png"),
            ("inline:0", "media/cc.png"),
            ("x&y.png", "media/dd.png"),
            ("a%20(1).png", "media/ee.png"),
            ("a(b(c)).png", "media/ff.png"),
            ("a(.png", "media/gg.png"),
            ("b's.png", "media/hh.png"),
        ]
        .into_iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect()
    }

    fn relinked(field: &str, dropped: &[usize]) -> String {
        let mut field = field.to_string();
        relink(&mut field, &links(), &dropped.iter().copied().collect());
        field
    }

    #[test]
    fn an_image_keeps_its_title_when_relinked() {
        assert_eq!(
            relinked(r#"![h](heart.png "A heart") ![](a%20b.png 'b')"#, &[]),
            r#"![h](media/aa.png "A heart") ![](media/bb.png 'b')"#
        );
    }

    #[test]
    fn a_name_is_relinked_however_html_writes_its_signs() {
        for src in ["b's.png", "b&#x27;s.png", "b&#39;s.png"] {
            assert_eq!(relinked(&format!(r#"<img src="{src}">"#), &[]), r#"<img src="media/hh.png">"#);
        }
        assert_eq!(relinked(r#"<img src="x&amp;y.png">"#, &[]), r#"<img src="media/dd.png">"#);
    }

    #[test]
    fn a_name_holding_brackets_is_relinked_whole() {
        assert_eq!(
            relinked("![](a%20(1).png) and ![x](a(b(c)).png) (aside)", &[]),
            "![](media/ee.png) and ![x](media/ff.png) (aside)"
        );
        assert_eq!(relinked("![](a(.png) b", &[]), "![](media/gg.png) b");
        // A later bracket closed by nothing leaves the name found.
        assert_eq!(relinked("(see ![](a(.png))", &[]), "(see ![](media/gg.png))");
        assert_eq!(relinked("![](a(.png) :)", &[]), "![](media/gg.png) :)");
    }

    #[test]
    fn a_huge_bracketed_name_never_slows_relinking() {
        let mut links = links();
        links.insert(format!("{}(.png", "a".repeat(20_000)), "media/zz.png".into());
        let mut field = "](()".repeat(50_000);
        let started = std::time::Instant::now();
        relink(&mut field, &links, &HashSet::new());
        assert!(started.elapsed() < std::time::Duration::from_secs(2), "{:?}", started.elapsed());
    }

    #[test]
    fn a_run_of_closing_brackets_relinks_quickly() {
        let mut links = links();
        links.insert(format!("{}(.png", "a".repeat(700)), "media/zz.png".into());
        let mut field = "]()))".repeat(200_000);
        let started = std::time::Instant::now();
        relink(&mut field, &links, &HashSet::new());
        assert!(started.elapsed() < std::time::Duration::from_secs(2), "{:?}", started.elapsed());
    }

    #[test]
    fn many_brackets_never_closed_relink_quickly() {
        let mut field = "![](a(b)".repeat(32_000);
        let started = std::time::Instant::now();
        relink(&mut field, &links(), &HashSet::new());
        assert!(started.elapsed() < std::time::Duration::from_secs(2), "{:?}", started.elapsed());
    }

    #[test]
    fn markdown_links_point_at_stored_files() {
        assert_eq!(
            relinked("![h](heart.png) ![](a%20b.png) ![w](https://e.com/x.png) ![i](inline:0)", &[]),
            "![h](media/aa.png) ![](media/bb.png) ![w](https://e.com/x.png) ![i](media/cc.png)"
        );
    }

    #[test]
    fn kept_html_sources_point_at_stored_files() {
        assert_eq!(
            relinked(
                "<table><tr><td><img src=\"heart.png\" alt=\"h\"><img src=\"x&amp;y.png\"></td></tr></table>",
                &[]
            ),
            "<table><tr><td><img src=\"media/aa.png\" alt=\"h\"><img src=\"media/dd.png\"></td></tr></table>"
        );
    }

    #[test]
    fn written_in_images_that_couldnt_be_kept_are_left_out() {
        assert_eq!(relinked("a ![i](inline:1) b", &[1]), "a  b");
        assert_eq!(relinked("<td>a <img alt=\"i\" src=\"inline:1\"> b</td>", &[1]), "<td>a  b</td>");
    }

    #[test]
    fn many_links_take_one_pass() {
        let mut links = HashMap::new();
        let mut field = String::new();
        for i in 0..20_000 {
            links.insert(format!("{i}.png"), format!("media/{i}.png"));
            let _ = write!(field, "![]({i}.png) ");
        }
        let started = std::time::Instant::now();
        relink(&mut field, &links, &HashSet::new());
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
        assert!(field.starts_with("![](media/0.png) ![](media/1.png)"));
    }
}
