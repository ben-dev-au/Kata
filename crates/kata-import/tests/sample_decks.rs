// SPDX-License-Identifier: AGPL-3.0-or-later
//! The web demo's sample decks read as the cards they're written to hold:
//! a paragraph that held no card would be a card lost from the demo.

use kata_import::notes::{self, NoteKind};

fn deck(name: &str) -> notes::NotesSource {
    let path = format!("{}/../../app/demo/decks/{name}.md", env!("CARGO_MANIFEST_DIR"));
    notes::read(&std::fs::read_to_string(path).expect("the sample deck is there"), name)
}

fn kinds(source: &notes::NotesSource) -> (usize, usize, usize) {
    let count = |kind| source.cards.iter().filter(|c| c.kind == kind).count();
    (count(NoteKind::Basic), count(NoteKind::Reversed), count(NoteKind::Cloze))
}

#[test]
fn every_sample_deck_reads_whole() {
    for (name, expected) in
        [("Rust", (7, 0, 1)), ("Git", (9, 0, 0)), ("Maths", (7, 0, 1)), ("Spanish", (0, 8, 0))]
    {
        let source = deck(name);
        assert_eq!(source.skipped, 0, "{name}: a paragraph held no card");
        assert_eq!(kinds(&source), expected, "{name}: basic, both ways, cloze");
        for card in &source.cards {
            // A cloze's answer is inside its front.
            let back_needed = card.kind != NoteKind::Cloze;
            assert!(!card.front.trim().is_empty(), "{name}: an empty front in {card:?}");
            assert!(!back_needed || !card.back.trim().is_empty(), "{name}: an empty back in {card:?}");
        }
    }
}
