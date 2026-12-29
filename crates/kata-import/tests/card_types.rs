// SPDX-License-Identifier: AGPL-3.0-or-later
//! Types that make several cards of a note: which one a Kata card asks as,
//! which is it turned round, and whose answers come with it.

use std::collections::{BTreeMap, HashMap};

use kata_core::ids::PromptKey;
use kata_core::model::CardKind;
use kata_import::plan::{self, Again, Choices, ImportPlan, Index, Side, SkipWhy};
use kata_import::{Note, NoteType, Package, SourceCard, SourceKind, SourceReview, SourceState, Template};

const NOW: i64 = 1_803_945_600_000;
const ANSWERED: i64 = 1_700_000_000_000;
const SOUND: &str = "[sound:a.mp3]";

/// A type whose cards ask and tell with these templates, and its notes, each
/// with its fields and the cards it has.
fn package(fields: &[&str], cards: &[(&str, &str)], notes: &[(&[&str], &[u32])]) -> Package {
    let words = |of: &[&str]| of.iter().map(ToString::to_string).collect::<Vec<_>>();
    let template = |(front, back): &(&str, &str)| Template {
        name: "Card".into(),
        front: (*front).into(),
        back: (*back).into(),
    };
    let mut package = Package {
        source: SourceKind::Anki,
        name: "made up".into(),
        decks: [(1, vec!["Words".to_string()])].into(),
        types: BTreeMap::new(),
        notes: vec![],
        cards: vec![],
        reviews: vec![],
        media: BTreeMap::new(),
        skipped: vec![],
    };
    let of_type = NoteType {
        name: "Made up".into(),
        fields: words(fields),
        templates: cards.iter().map(template).collect(),
        css: String::new(),
        cloze: false,
    };
    package.types.insert(8, of_type);
    for (id, (values, ords)) in (1..).zip(notes) {
        let guid = format!("g{id}");
        package.notes.push(Note { id, guid, mid: 8, modified_s: 5, fields: words(values), tags: vec![] });
        for &ord in *ords {
            let card = id * 10 + i64::from(ord);
            let state = SourceState::Review;
            package.cards.push(SourceCard { id: card, note: id, deck: 1, ord, state, suspended: false });
            let at_ms = ANSWERED + i64::from(ord);
            package.reviews.push(SourceReview { card, at_ms, grade: 3, duration_ms: 4000, kind: 1 });
        }
    }
    package
}

fn planned(package: &Package) -> ImportPlan {
    plan::build(package, &HashMap::new(), Again::Update, NOW)
}

/// A card's kind, front, back, and whose answers each of its prompts has: the
/// place of the file's card in its type.
type Came = (CardKind, String, String, Vec<(PromptKey, i64)>);

fn came(plan: &ImportPlan) -> Vec<Came> {
    let of = |c: &plan::PlannedCard| {
        let answers = c.card.reviews.iter().map(|r| (r.key, r.at_ms - ANSWERED)).collect();
        (c.card.new.kind, c.card.new.front.clone(), c.card.new.back.clone(), answers)
    };
    plan.cards.iter().map(of).collect()
}

fn one(fields: &[&str], cards: &[(&str, &str)], note: &[&str], ords: &[u32]) -> Came {
    let plan = planned(&package(fields, cards, &[(note, ords)]));
    assert_eq!(plan.skipped, [], "left out");
    came(&plan).remove(0)
}

const WORDS: [&str; 3] = ["Word", "Audio", "Meaning"];
const INU: [&str; 3] = ["inu", SOUND, "dog"];
const READ: (&str, &str) = ("{{Word}}", "{{Audio}} {{Meaning}}");
const HEARD: (&str, &str) = ("{{Audio}}", "{{Word}} {{Meaning}}");
const SAID: (&str, &str) = ("{{Meaning}}", "{{Word}} {{Audio}}");

#[test]
fn a_card_asking_with_a_sound_alone_is_neither_way_of_the_pair() {
    for (cards, front, back) in
        [([HEARD, READ, SAID], 1, 2), ([READ, HEARD, SAID], 0, 2), ([READ, SAID, HEARD], 0, 1)]
    {
        let (kind, asks, tells, answers) = one(&WORDS, &cards, &INU, &[0, 1, 2]);
        assert_eq!((kind, asks.as_str()), (CardKind::Reversed, "inu"));
        assert!(tells.contains("dog") && !tells.contains("inu"), "{tells}");
        let mut want = vec![(PromptKey::Front, front), (PromptKey::Back, back)];
        want.sort_by_key(|(_, ord)| *ord);
        assert_eq!(answers, want);
    }
}

#[test]
fn a_pair_of_which_one_only_asks_with_a_sound_is_asked_one_way() {
    for (cards, front) in [([HEARD, READ], 1), ([READ, HEARD], 0)] {
        let (kind, asks, _, answers) = one(&WORDS, &cards, &INU, &[0, 1]);
        assert_eq!((kind, asks.as_str()), (CardKind::Basic, "inu"));
        assert_eq!(answers, [(PromptKey::Front, front)]);
    }
}

#[test]
fn a_later_card_that_isnt_the_first_turned_round_gives_no_answers() {
    // Pairs of their own.
    let fields = ["Q1", "A1", "Q2", "A2", "Q3", "A3"];
    let cards = [("{{Q1}}", "{{A1}}"), ("{{Q2}}", "{{A2}}"), ("{{Q3}}", "{{A3}}")];
    let (kind, front, _, answers) = one(&fields, &cards, &["q1", "a1", "q2", "a2", "q3", "a3"], &[0, 1, 2]);
    assert_eq!((kind, front.as_str(), answers), (CardKind::Basic, "q1", vec![(PromptKey::Front, 0)]));
    // A word asked again in another setting, before it's asked for.
    let fields = ["Word", "Picture", "Sentence", "Meaning"];
    let cards = [
        ("{{Word}}{{Picture}}", "{{Meaning}}"),
        ("{{Word}}{{Sentence}}", "{{Meaning}}"),
        ("{{Meaning}}", "{{Word}}"),
    ];
    let (kind, front, back, answers) =
        one(&fields, &cards, &["inu", "a kennel", "inu da", "dog"], &[0, 1, 2]);
    assert!(front.contains("inu") && front.contains("a kennel"), "{front}");
    assert!(back.contains("dog") && !back.contains("kennel"), "{back}");
    assert_eq!((kind, answers), (CardKind::Reversed, vec![(PromptKey::Front, 0), (PromptKey::Back, 2)]));
}

#[test]
fn what_the_source_fills_in_itself_is_no_field() {
    let cards = [
        ("{{Deck}}{{Front}}", "{{Back}}"),
        ("{{Front}}{{Tags}}", "{{Back}}"),
        ("{{Deck}}{{Back}}", "{{Front}}"),
    ];
    let (kind, front, back, answers) = one(&["Front", "Back"], &cards, &["f", "b"], &[0, 1, 2]);
    assert_eq!((kind, front.as_str(), back.as_str()), (CardKind::Reversed, "f", "b"));
    assert_eq!(answers, [(PromptKey::Front, 0), (PromptKey::Back, 2)]);
}

const TERMS: [&str; 3] = ["Picture", "Term", "Definition"];
const SEEN: (&str, &str) = ("{{#Picture}}{{Picture}}{{/Picture}}", "{{Term}}");

#[test]
fn a_note_whose_first_card_has_nothing_to_ask_comes_in_as_one_it_has() {
    let term = ("{{Term}}", "{{Definition}}");
    let turned = ("{{Definition}}", "{{Term}}");
    let typed = ("{{Term}}{{type:Definition}}", "{{Definition}}");
    let beside = ("{{Picture}}{{Term}}", "{{Definition}}");
    let (front, back) = ((PromptKey::Front, 1), (PromptKey::Back, 2));
    for (cards, ords, kind, answers) in [
        (vec![SEEN, term, turned], vec![1, 2], CardKind::Reversed, vec![front, back]),
        (vec![SEEN, term, turned], vec![1], CardKind::Basic, vec![front]),
        (vec![SEEN, typed], vec![1], CardKind::Typed, vec![front]),
        (vec![SEEN, beside, turned], vec![1, 2], CardKind::Reversed, vec![front, back]),
    ] {
        let came = one(&TERMS, &cards, &["", "leaf", "green"], &ords);
        assert_eq!(came, (kind, "leaf".into(), "green".into(), answers), "{cards:?}");
    }
    // One with nothing any of its cards can ask is still left out.
    let plan = planned(&package(&TERMS, &[SEEN, term], &[(&["", "", "green"], &[1])]));
    assert_eq!((plan.cards.len(), plan.skipped), (0, vec![(SkipWhy::EmptyFront, 1)]));
}

#[test]
fn a_notes_preview_is_the_card_it_comes_in_as() {
    let cards = [SEEN, ("{{Term}}", "{{Definition}}"), ("{{Definition}}", "{{Term}}")];
    let package = package(&TERMS, &cards, &[(&["", "leaf", "green"], &[1, 2])]);
    let index = Index::new(&package);
    let shown = plan::preview(&package, &index, &Choices::default(), 0).unwrap();
    assert_eq!(shown.new, planned(&package).cards[0].card.new);
}

#[test]
fn a_note_with_nothing_on_the_side_chosen_for_it_isnt_placed_another_way() {
    let cards = [("{{Term}}", "{{Definition}}"), ("{{Definition}}", "{{Term}}")];
    let package = package(&TERMS, &cards, &[(&["", "leaf", "green"], &[0, 1])]);
    let mut choices = Choices::default();
    choices.fields.insert("8".into(), vec![Side::Front, Side::Back, Side::Back]);
    let index = Index::new(&package);
    let got = plan::preview(&package, &index, &choices, 0).map(|p| p.new.front);
    assert_eq!(got, Err(SkipWhy::EmptyFront));
}
