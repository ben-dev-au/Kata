// SPDX-License-Identifier: AGPL-3.0-or-later
//! Importing: batches that fold each prompt once, answers that keep their
//! own times, and the source and added marks that let a file come in again.

mod common;

use common::{HOUR_MS, T0, card, device_at, send};
use kata_core::fold_count;
use kata_core::ids::{PromptKey, PromptRef};
use kata_core::model::{CardKind, Grade, StudyMode};

const MINUTE_MS: i64 = 60_000;

/// One basic card answered `n` times a minute apart, on its own device.
fn answered(n: i64) -> (kata_core::store::Library, PromptRef) {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("Deck", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    let prompt = PromptRef { card: id, key: PromptKey::Front };
    for i in 0..n {
        let grade = if i % 5 == 0 { Grade::Again } else { Grade::Good };
        lib.review_at(prompt, grade, StudyMode::Flip, 1_000, T0 + HOUR_MS + i * MINUTE_MS).unwrap();
    }
    (lib, prompt)
}

fn schedule(lib: &kata_core::store::Library, prompt: PromptRef) -> kata_core::scheduler::PromptSchedule {
    let card = lib.card(prompt.card).unwrap().unwrap();
    card.prompts.into_iter().find(|(k, _)| *k == prompt.key).unwrap().1
}

#[test]
fn apply_remote_folds_each_prompt_once() {
    let (a, prompt) = answered(60);
    let (mut b, _) = device_at(T0);
    let before = fold_count();
    send(&a, &mut b);
    assert_eq!(fold_count() - before, 1, "60 answers to one prompt fold once");
    assert_eq!(schedule(&b, prompt), schedule(&a, prompt));
}

#[test]
fn rebuild_folds_each_prompt_once() {
    let (mut a, prompt) = answered(60);
    let want = schedule(&a, prompt);
    let before = fold_count();
    a.rebuild_projection().unwrap();
    assert_eq!(fold_count() - before, 1);
    assert_eq!(schedule(&a, prompt), want);
}

#[test]
fn a_learning_step_every_minute_for_an_hour_folds_as_answered() {
    // 60 answers a minute apart, sent as one batch, give the schedule the
    // answering device worked out one answer at a time.
    let (a, prompt) = answered(60);
    let (mut b, _) = device_at(T0);
    send(&a, &mut b);
    let (got, want) = (schedule(&b, prompt), schedule(&a, prompt));
    assert_eq!(got, want);
    assert_eq!(got.reps, 60);
}
