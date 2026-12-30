// SPDX-License-Identifier: AGPL-3.0-or-later
//! Cards that lack something: no front, no back, nothing hidden, or a
//! picture whose hidden parts can't be read. Each waits until the person
//! settles it, alone or with the others of its type that lack the same.

use kata_core::model::CardKind;

use super::choices::Choices;
use super::{Side, SkipWhy};

/// What stands in for a side a card lacks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum With {
    /// One of its fields, or a text file's columns, by place.
    Field(usize),
    /// Words written for it.
    Words(String),
}

/// What a card settled is given, for each side it lacked.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Fill {
    pub front: Option<With>,
    pub back: Option<With>,
}

impl Fill {
    /// These, with what `other` gives the sides this leaves.
    fn or(&self, other: &Fill) -> Fill {
        Fill {
            front: self.front.clone().or_else(|| other.front.clone()),
            back: self.back.clone().or_else(|| other.back.clone()),
        }
    }

    /// Whether both sides are asked of the one field.
    fn is_one_field(&self) -> bool {
        matches!((&self.front, &self.back), (Some(With::Field(front)), Some(With::Field(back))) if front == back)
    }

    /// Where the fields go once these take their sides: whatever filled a
    /// side before gives way.
    pub(super) fn placed(&self, sides: &[Side]) -> Vec<Side> {
        let mut placed = sides.to_vec();
        for (side, with) in [(Side::Front, &self.front), (Side::Back, &self.back)] {
            let Some(with) = with else { continue };
            placed.iter_mut().filter(|s| **s == side).for_each(|s| *s = Side::Out);
            if let With::Field(at) = with
                && let Some(field) = placed.get_mut(*at).filter(|s| **s != Side::Picture)
            {
                *field = side;
            }
        }
        placed
    }

    /// Those of these that name a field.
    fn by_field(&self) -> Fill {
        let field = |with: &Option<With>| with.clone().filter(|with| matches!(with, With::Field(_)));
        Fill { front: field(&self.front), back: field(&self.back) }
    }

    /// `given`, with these for the sides a card still lacks, and those
    /// sides, as `lacks` says of it given so much.
    fn for_lacks(&self, given: &Fill, lacks: impl Fn(&Fill) -> Option<SkipWhy>) -> (Fill, Vec<Side>) {
        let (mut fill, mut tried, mut lacking) = (given.clone(), given.clone(), Vec::new());
        while let Some(why) = lacks(&tried) {
            let Some(side) = side_of(why) else { break };
            let (own, given, now) = match side {
                Side::Front => (&self.front, &mut fill.front, &mut tried.front),
                _ => (&self.back, &mut fill.back, &mut tried.back),
            };
            if now.is_some() {
                break;
            }
            lacking.push(side);
            given.clone_from(own);
            // With nothing for this side, any words tell whether it lacks its other.
            *now = own.clone().or_else(|| Some(With::Words("?".into())));
        }
        (fill, lacking)
    }

    /// The words written for `side`.
    pub(super) fn words(&self, side: Side) -> Option<&str> {
        match if side == Side::Front { &self.front } else { &self.back } {
            Some(With::Words(words)) => Some(words),
            _ => None,
        }
    }
}

/// How a card that lacks something is settled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Settle {
    /// It comes in with these; a picture whose hidden parts are lost comes
    /// in whole.
    Keep(Fill),
    /// It stays out.
    Out,
    /// It is asked about again, whatever its type settles.
    Asked,
}

/// How one card is settled by itself, and what it lacked then: that holds
/// though a kind or a column chosen since gives it what it lacked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alone {
    pub why: SkipWhy,
    pub settle: Settle,
    /// What each of its fields held then, if that is known. Mended in the
    /// file since, it is held to nothing it no longer lacks.
    pub held: Option<Vec<Held>>,
}

/// What a field of a note holds: of two, the greater can give a card more.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Held {
    #[default]
    Nothing,
    /// Words, or a picture.
    Words,
    /// A cloze that hides something.
    Cloze,
}

/// How the cards of a type that lack the same are settled together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Together {
    /// Its place among all of these, in the order chosen.
    pub at: usize,
    pub settle: Settle,
    /// Decks ticked since: it isn't said of their cards, nor of those of the
    /// decks inside them.
    pub except: Vec<Vec<String>>,
}

/// How a card that lacks something stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stands {
    /// It waits to be settled, and doesn't come in until it is.
    Asks,
    Kept,
    Left,
}

/// A card that lacks something, or did until it was settled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Check {
    pub why: SkipWhy,
    pub stands: Stands,
    /// Settled with its type's others, not alone.
    pub together: bool,
}

/// How a card is to be made.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(super) struct How {
    /// With its fields where the file has them, whatever is chosen for its
    /// type.
    pub as_file: bool,
    pub fill: Fill,
    /// With its whole picture showing.
    pub whole: bool,
    /// Whatever it lacks.
    pub bare: bool,
}

/// A card as it is settled.
pub(super) struct Settled<T> {
    /// The card, or why it doesn't come in.
    pub made: Result<T, SkipWhy>,
    /// How it stands, if it lacks something.
    pub check: Option<Check>,
    /// What it was given, though it may lack more.
    pub fill: Fill,
}

impl<T> Settled<T> {
    /// One that lacks nothing that can be settled.
    pub fn plain(made: Result<T, SkipWhy>) -> Self {
        Settled { made, check: None, fill: Fill::default() }
    }

    /// What it was given for one side while it waits for the other.
    pub fn given(&self) -> Option<Box<Fill>> {
        let is_asked = self.check.is_some_and(|c| c.stands == Stands::Asks);
        (is_asked && self.fill != Fill::default()).then(|| Box::new(self.fill.clone()))
    }
}

/// What the choices say of one card that may lack something.
pub(super) struct Asking<'c> {
    pub choices: &'c Choices,
    /// What is said of this card alone.
    own: Option<&'c Settle>,
    /// What it lacked when it was settled by itself.
    lacked: Option<SkipWhy>,
    /// Whether it was mended in its file since.
    is_mended: bool,
    /// The deck it is in.
    path: &'c [String],
    /// Its type, as the choices name it.
    type_id: String,
}

/// The side a card that lacks `why` is to be given, if it is one.
const fn side_of(why: SkipWhy) -> Option<Side> {
    match why {
        SkipWhy::EmptyFront => Some(Side::Front),
        SkipWhy::EmptyBack | SkipWhy::NoCloze => Some(Side::Back),
        _ => None,
    }
}

/// Whether what a card lacks can be settled.
const fn can_be_settled(why: SkipWhy) -> bool {
    matches!(why, SkipWhy::EmptyFront | SkipWhy::EmptyBack | SkipWhy::NoCloze | SkipWhy::ImageOcclusion)
}

impl<'c> Asking<'c> {
    /// The card kept by `key`, in the deck at `path`; `is_mended` tells
    /// whether its file was mended since it was settled by itself.
    pub fn new(
        choices: &'c Choices,
        key: &str,
        path: &'c [String],
        type_id: String,
        is_mended: impl FnOnce(&Alone) -> bool,
    ) -> Self {
        let is_out = choices.cards.get(key).is_some_and(|row| row.include == Some(false));
        let alone = choices.settled.get(key).filter(|_| !is_out);
        let own = if is_out { Some(&Settle::Out) } else { alone.map(|alone| &alone.settle) };
        // Nothing chosen for a type gives a picture its hidden parts.
        let holds = |alone: &&Alone| alone.settle != Settle::Asked && alone.why != SkipWhy::ImageOcclusion;
        let lacked = alone.filter(holds).map(|alone| alone.why);
        let is_mended = lacked.is_some() && alone.is_some_and(is_mended);
        Asking { choices, own, lacked, is_mended, path, type_id }
    }

    /// What is said of the cards of its type that lack `why`, but for what
    /// isn't said of its deck.
    fn groups(&self, why: SkipWhy) -> impl Iterator<Item = (usize, &Settle)> {
        self.choices
            .groups
            .get(&(self.type_id.clone(), why))
            .into_iter()
            .flatten()
            .filter(|said| !said.except.iter().any(|deck| self.path.starts_with(deck)))
            .map(|said| (said.at, &said.settle))
    }

    /// The card as settled.
    pub fn settle<T>(&self, make: impl Fn(&How) -> Result<T, SkipWhy>) -> Settled<T> {
        let Some(why) = self.lacked.filter(|_| self.is_mended) else {
            return self.settled(self.own, self.lacked, &make);
        };
        // Mended since: what was said of it holds only for what it still lacks.
        let without = self.settled(None, None, &make);
        let lacks = |fill: &Fill| make(&How { fill: fill.clone(), ..How::default() }).err();
        // Words written for the others are no part of the card.
        let fields = without.fill.by_field();
        let own = match self.own {
            Some(Settle::Keep(fill)) => {
                let (fill, _) = fill.for_lacks(&fields, lacks);
                (fill != fields).then_some(Settle::Keep(fill))
            }
            own => {
                let (_, lacking) = Fill::default().for_lacks(&fields, lacks);
                own.filter(|_| side_of(why).is_some_and(|side| lacking.contains(&side))).cloned()
            }
        };
        own.map_or(without, |own| self.settled(Some(&own), None, &make))
    }

    /// The card with `own` said of it alone, when it lacked `lacked`.
    fn settled<T>(
        &self,
        own: Option<&Settle>,
        lacked: Option<SkipWhy>,
        make: &impl Fn(&How) -> Result<T, SkipWhy>,
    ) -> Settled<T> {
        let first = make(&How::default());
        let lack_of = |made: &Result<T, SkipWhy>| made.as_ref().err().copied();
        let now = lack_of(&first);
        if now.is_some_and(|why| !can_be_settled(why)) {
            return Settled::plain(first);
        }
        // What a field chosen for the type gave is still the type's to undo.
        let as_file = || {
            let is_changed = self.choices.fields.contains_key(&self.type_id);
            is_changed.then(|| lack_of(&make(&How { as_file: true, ..How::default() })))?
        };
        let was = as_file().filter(|why| can_be_settled(*why));
        // One settled by itself keeps to that though it lacks nothing now:
        // what was chosen since to complete it isn't what was said of it.
        let Some(why) = now.or(was).or(lacked) else { return Settled::plain(first) };
        let whole = why == SkipWhy::ImageOcclusion;
        let is_out = first.is_ok() && own == Some(&Settle::Out);
        if whole && !is_out && make(&How { whole, ..How::default() }).is_err() {
            return Settled::plain(first);
        }
        let as_is = |made, why, stands, together| Settled {
            made,
            check: Some(Check { why, stands, together }),
            fill: Fill::default(),
        };
        let mut fill = match own {
            Some(Settle::Out) => return as_is(Err(why), why, Stands::Left, false),
            Some(Settle::Asked) => {
                let why = was.unwrap_or(why);
                return as_is(Err(why), why, Stands::Asks, false);
            }
            Some(Settle::Keep(fill)) => fill.clone(),
            None if now.is_none() => return as_is(first, why, Stands::Kept, true),
            None => Fill::default(),
        };
        let together = own.is_none();
        let keep = |fill: &Fill| make(&How { fill: fill.clone(), whole, ..How::default() });
        let mut lacking = why;
        if !together {
            match keep(&fill) {
                Ok(card) => return Settled { fill, ..as_is(Ok(card), why, Stands::Kept, false) },
                Err(still) => lacking = still,
            }
        }
        // A card may lack one side, then the other once the first is given:
        // each time round gives a side, so there are few.
        // Where among them its first side was given with the others.
        let mut since = None;
        'sides: loop {
            for (at, settle) in self.groups(lacking) {
                let given = match settle {
                    // Those left out were the ones waiting then: none settled
                    // by itself, nor given its other side only later.
                    Settle::Out if together && since.is_none_or(|since: usize| since < at) => {
                        return Settled { fill, ..as_is(Err(lacking), lacking, Stands::Left, true) };
                    }
                    Settle::Out | Settle::Asked => continue,
                    Settle::Keep(given) => fill.or(given),
                };
                // The field that fills its other side can't fill this one too.
                if given.is_one_field() {
                    continue;
                }
                match keep(&given) {
                    Ok(card) => {
                        return Settled { fill: given, ..as_is(Ok(card), why, Stands::Kept, together) };
                    }
                    Err(still) if still != lacking && given != fill => {
                        (fill, lacking, since) = (given, still, Some(at));
                        continue 'sides;
                    }
                    Err(_) => {}
                }
            }
            return Settled { fill, ..as_is(Err(lacking), lacking, Stands::Asks, false) };
        }
    }
}

/// What a card of `kind` with these sides lacks to ask and answer. A cloze
/// that hides nothing is told apart where its kind is worked out.
pub(super) fn lacks_answer(kind: CardKind, back: &str, extra: &str) -> bool {
    !matches!(kind, CardKind::Cloze | CardKind::Picture) && back.trim().is_empty() && extra.trim().is_empty()
}
