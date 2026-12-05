// SPDX-License-Identifier: AGPL-3.0-or-later
//! The memory re-rendering takes. A card of many empty choices passes every
//! limit (empty strings count no bytes) yet renders to megabytes, so idle
//! re-rendering holds a batch of such cards one at a time, not 64 (found by
//! review: about 32 MB a card for a million choices, near 2 GB for 64).
//!
//! One test, run alone in this binary, since the peak is the process's.

use kata_core::clock::ManualClock;
use kata_core::event::CardField;
use kata_core::model::{CardKind, NewCard};
use kata_core::store::Library;
use peak_alloc::PeakAlloc;

#[global_allocator]
static MEMORY: PeakAlloc = PeakAlloc;

const T0: i64 = 1_764_800_000_000;
const CARDS: usize = 8;
const CHOICES: usize = 100_000;

const fn kb(bytes: usize) -> usize {
    bytes / 1024
}

#[test]
fn rerendering_holds_large_cards_one_at_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let mut library =
        Library::open(&dir.path().join("library.kata"), Box::new(ManualClock::new(T0))).unwrap();
    let deck = library.create_deck("Deck", None).unwrap();
    for _ in 0..CARDS {
        let card = library
            .add_card(
                deck,
                NewCard {
                    kind: CardKind::MultipleChoice,
                    front: "Which?".into(),
                    back: "A".into(),
                    extra: String::new(),
                    tags: Vec::new(),
                },
            )
            .unwrap();
        library.edit_card(card, vec![CardField::Choices(vec![String::new(); CHOICES])]).unwrap();
    }
    library.rebuild_projection().unwrap();

    // One card's worth, rendered and stored alone.
    MEMORY.reset_peak_usage();
    let before = MEMORY.current_usage();
    assert!(library.rerender(1).unwrap() > 0);
    let one = MEMORY.peak_usage() - before;

    library.rebuild_projection().unwrap();
    MEMORY.reset_peak_usage();
    let before = MEMORY.current_usage();
    let mut looked = 0;
    while looked < CARDS {
        let n = library.rerender(64).unwrap();
        assert!(n > 0);
        looked += n as usize;
    }
    let all = MEMORY.peak_usage() - before;
    println!("one card {} KB, a batch of {CARDS} {} KB", kb(one), kb(all));
    assert!(
        all < one * 2,
        "a batch of {CARDS} large cards peaked at {} KB, one alone at {} KB",
        kb(all),
        kb(one)
    );
}
