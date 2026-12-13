// SPDX-License-Identifier: AGPL-3.0-or-later
//! How long answers take: a seen prompt's time is the mean of the last
//! 500 answers to seen prompts, a new prompt's the mean of the last 100
//! first answers, each answer 2 s at least and distracted ones left out
//! (decision 108), with defaults until there are enough.

mod common;

use common::{T0, card, device_at};
use kata_core::clock::ManualClock;
use kata_core::ids::{CardId, PromptKey, PromptRef};
use kata_core::model::{CardKind, Grade, StudyMode};
use kata_core::store::{AnswerTimes, Library};

const DEFAULTS: AnswerTimes = AnswerTimes { seen_ms: 10_000, new_ms: 25_000 };

struct Answers {
    lib: Library,
    clock: ManualClock,
    deck: kata_core::ids::DeckId,
    /// A card answered once already, for seen answers.
    seen: PromptRef,
}

impl Answers {
    fn new() -> Self {
        let (mut lib, clock) = device_at(T0);
        let deck = lib.create_deck("Times", None).unwrap();
        let id = lib.add_card(deck, card(CardKind::Basic, "Seen")).unwrap();
        let seen = PromptRef { card: id, key: PromptKey::Front };
        let mut answers = Self { lib, clock, deck, seen };
        answers.answer(seen, 25_000);
        answers
    }

    fn answer(&mut self, prompt: PromptRef, duration_ms: u32) -> kata_core::ids::EventId {
        self.clock.advance(60_000);
        self.lib.review(prompt, Grade::Good, StudyMode::Flip, duration_ms).unwrap().review
    }

    /// Answers to the prompt already seen, one per duration.
    fn seen(&mut self, durations: impl IntoIterator<Item = u32>) {
        for ms in durations {
            self.answer(self.seen, ms);
        }
    }

    /// First answers, each to a new card's only prompt.
    fn first(&mut self, durations: impl IntoIterator<Item = u32>) -> Vec<CardId> {
        let mut cards = Vec::new();
        for ms in durations {
            let id = self.lib.add_card(self.deck, card(CardKind::Basic, "New")).unwrap();
            self.answer(PromptRef { card: id, key: PromptKey::Front }, ms);
            cards.push(id);
        }
        cards
    }

    fn times(&self) -> AnswerTimes {
        self.lib.answer_times().unwrap()
    }
}

#[test]
fn the_mean_of_recent_answers() {
    let mut a = Answers::new();
    // 50 seen answers at 4 s and 10 at 34 s: the mean is 9 s (the median
    // would be 4 s).
    a.seen(std::iter::repeat_n(4_000, 50));
    a.seen(std::iter::repeat_n(34_000, 10));
    // 19 first answers at 5 s, and the setup's first answer at 25 s: the
    // mean is 6 s.
    a.first(std::iter::repeat_n(5_000, 19));
    assert_eq!(a.times(), AnswerTimes { seen_ms: 9_000, new_ms: 6_000 });
    // A mean that falls between whole milliseconds is rounded down.
    a.seen([4_001]);
    assert_eq!(a.times().seen_ms, 8_918);
}

#[test]
fn only_the_most_recent_count() {
    let mut a = Answers::new();
    a.seen(std::iter::repeat_n(50_000, 100));
    a.seen(std::iter::repeat_n(5_000, 500));
    a.first(std::iter::repeat_n(50_000, 20));
    a.first(std::iter::repeat_n(8_000, 100));
    assert_eq!(a.times(), AnswerTimes { seen_ms: 5_000, new_ms: 8_000 });
}

/// An answer over a minute and over five times the usual one is distracted
/// (decision 108) and left out of the mean.
#[test]
fn a_stray_hour_long_answer_is_left_out() {
    let mut a = Answers::new();
    a.seen(std::iter::repeat_n(5_000, 50));
    a.seen([3_600_000]);
    assert_eq!(a.times().seen_ms, 5_000);
    // Each answer counts as 2 s at least, so all quick answers give 2 s.
    let mut b = Answers::new();
    b.seen(std::iter::repeat_n(300, 50));
    assert_eq!(b.times().seen_ms, 2_000);
    // Where an hour is the usual answer, none is distracted.
    let mut c = Answers::new();
    c.seen(std::iter::repeat_n(3_600_000, 50));
    assert_eq!(c.times().seen_ms, 3_600_000);
}

/// A slow answer among slow ones is a real one: 49 at a minute and one at
/// 70 s average 60.2 s.
#[test]
fn a_slow_answer_among_slow_ones_counts_in_full() {
    let mut a = Answers::new();
    a.seen(std::iter::repeat_n(60_000, 49));
    a.seen([70_000]);
    assert_eq!(a.times().seen_ms, 60_200);
}

#[test]
fn defaults_until_there_are_enough() {
    let mut a = Answers::new();
    assert_eq!(a.times(), DEFAULTS, "with one first answer");
    a.seen(std::iter::repeat_n(4_000, 49));
    a.first(std::iter::repeat_n(6_000, 18));
    assert_eq!(a.times(), DEFAULTS, "49 seen answers, 19 first answers");
    a.seen([4_000]);
    a.first([6_000]);
    // The setup's 25 s first answer and 19 at 6 s: a mean of 6.95 s.
    assert_eq!(a.times(), AnswerTimes { seen_ms: 4_000, new_ms: 6_950 }, "50 and 20");
}

#[test]
fn a_retracted_answer_does_not_count() {
    let mut a = Answers::new();
    a.seen(std::iter::repeat_n(4_000, 49));
    let last = a.answer(a.seen, 4_000);
    assert_eq!(a.times().seen_ms, 4_000);
    a.lib.retract(last).unwrap();
    assert_eq!(a.times().seen_ms, 10_000, "49 left");
}

/// Undoing a prompt's first answer makes its next answer the first.
#[test]
fn a_retracted_first_answer_hands_on() {
    let mut a = Answers::new();
    let cards = a.first(std::iter::repeat_n(6_000, 19));
    let id = a.lib.add_card(a.deck, card(CardKind::Basic, "Undone")).unwrap();
    let prompt = PromptRef { card: id, key: PromptKey::Front };
    let first = a.answer(prompt, 50_000);
    let second = a.answer(prompt, 6_000);
    // 21 first answers: the setup's 25 s, 19 at 6 s and the 50 s one; undo
    // it and the 6 s answer is that prompt's first, so the mean falls from
    // 9 s to 6.9 s.
    assert_eq!(a.times().new_ms, 9_000);
    a.lib.retract(first).unwrap();
    assert_eq!(a.times().new_ms, 6_904);
    let firsts = |lib: &Library| {
        let snapshot = lib.snapshot().unwrap();
        let reviews = snapshot.tables.into_iter().find(|t| t.name == "reviews").unwrap();
        let at = reviews.columns.iter().position(|c| c == "first").unwrap();
        reviews.rows.iter().filter(|r| r[at] == kata_core::store::Cell::Integer(1)).count()
    };
    assert_eq!(firsts(&a.lib), cards.len() + 2, "one first answer a prompt");
    // The count holds either way; the flag itself has moved.
    let flagged = |lib: &Library| {
        let snapshot = lib.snapshot().unwrap();
        let reviews = snapshot.tables.into_iter().find(|t| t.name == "reviews").unwrap();
        let col = |name: &str| reviews.columns.iter().position(|c| c == name).unwrap();
        let (device, seq, card, first) = (col("device"), col("seq"), col("card"), col("first"));
        let of_card = kata_core::store::Cell::Blob(id.as_uuid().as_bytes().to_vec());
        reviews
            .rows
            .iter()
            .filter(|r| r[card] == of_card && r[first] == kata_core::store::Cell::Integer(1))
            .map(|r| (r[device].clone(), r[seq].clone()))
            .collect::<Vec<_>>()
    };
    let cell = |e: kata_core::ids::EventId| {
        (
            kata_core::store::Cell::Blob(e.device.as_uuid().as_bytes().to_vec()),
            kata_core::store::Cell::Integer(i64::try_from(e.seq).unwrap()),
        )
    };
    assert_eq!(flagged(&a.lib), [cell(second)], "the second answer alone is the first");
    let before = a.lib.snapshot().unwrap();
    a.lib.rebuild_projection().unwrap();
    assert_eq!(a.lib.snapshot().unwrap(), before);
}
