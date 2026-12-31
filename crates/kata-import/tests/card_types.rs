// SPDX-License-Identifier: AGPL-3.0-or-later
//! Types that make several cards of a note, or ask with what a note may
//! lack: what the one Kata card asks and tells, and whose answers it takes.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::num::NonZeroU16;

use kata_core::clock::ManualClock;
use kata_core::event::CardField;
use kata_core::ids::{CardId, PromptKey};
use kata_core::model::{CardKind, Grade};
use kata_core::store::{HeldAnswers, ImportBatch, ImportCollection, Library};
use kata_import::plan::{
    self, Again, Alone, Choices, Fill, ImportPlan, Index, RowChoice, Settle, Side, SkipWhy, With,
};
use kata_import::{
    MediaEntry, Note, NoteType, Package, SourceCard, SourceKind, SourceReview, SourceState, Template,
};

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

const TERMS: [&str; 3] = ["Picture", "Term", "Definition"];
const SEEN: (&str, &str) = ("{{#Picture}}{{Picture}}{{/Picture}}", "{{Term}}");
const TERM: (&str, &str) = ("{{Term}}", "{{Definition}}");
const TURNED: (&str, &str) = ("{{Definition}}", "{{Term}}");

#[test]
fn a_card_of_many_asks_as_the_first_and_takes_its_answers() {
    let cards = [TERM, TURNED, SEEN];
    let came = one(&TERMS, &cards, &["", "leaf", "green"], &[0, 1]);
    assert_eq!(came, (CardKind::Basic, "leaf".into(), "green".into(), vec![(PromptKey::Front, 0)]));
}

#[test]
fn a_note_with_nothing_the_first_card_asks_from_asks_as_the_next_that_can() {
    let typed = ("{{Term}}{{type:Definition}}", "{{Definition}}");
    let beside = ("{{Picture}}{{Term}}", "{{Definition}}");
    // A style is no question, though it's something.
    for blank in ["", SOUND, "<style>.a { color: red }</style>"] {
        for (cards, kind) in [
            (vec![SEEN, TERM, TURNED], CardKind::Basic),
            (vec![SEEN, beside, TURNED], CardKind::Basic),
            (vec![SEEN, typed], CardKind::Typed),
        ] {
            let came = one(&TERMS, &cards, &[blank, "leaf", "green"], &[1]);
            let answers = vec![(PromptKey::Front, 1)];
            assert_eq!(came, (kind, "leaf".into(), "green".into(), answers), "{blank:?} {cards:?}");
        }
    }
    let plan = planned(&package(&TERMS, &[SEEN, TERM, TURNED], &[(&["", "", ""], &[1])]));
    assert_eq!((plan.cards.len(), plan.skipped), (0, vec![(SkipWhy::EmptyFront, 1)]));
}

/// The question on the front keeps its own answers, its schedule, not those of
/// another card.
#[test]
fn a_note_asked_as_a_later_card_takes_that_cards_answers() {
    let fields = ["Word", "Meaning", "Class", "Audio"];
    let cards = [
        ("{{Audio}} {{Class}} {{type:Word}}", "{{Word}} {{Meaning}}"),
        ("{{Meaning}} {{Class}} {{type:Word}}", "{{Word}}"),
    ];
    let asked = |audio: &str, sides: Option<Vec<Side>>, kind: Option<CardKind>| {
        let mut package = package(&fields, &cards, &[(&["inu", "dog", "noun", audio], &[0, 1])]);
        package.reviews[0].grade = 1;
        let mut choices = Choices::default();
        choices.decks.insert(vec![], RowChoice { kind, ..RowChoice::default() });
        choices.fields.extend(sides.map(|sides| ("8".to_string(), sides)));
        let card = plan::build(&package, &HashMap::new(), choices, NOW).cards.remove(0).card;
        let answers: Vec<_> = card.reviews.iter().map(|r| (r.key, r.at_ms - ANSWERED, r.grade)).collect();
        (card.new.front, answers)
    };
    let (first, later) = ((PromptKey::Front, 0, Grade::Again), (PromptKey::Front, 1, Grade::Good));
    let (front, answers) = asked(SOUND, None, None);
    assert!(front.contains("dog"), "{front}");
    assert_eq!(answers, [later]);
    // Whatever is chosen of another field, or of its kind.
    let mut sides = vec![Side::Back, Side::Front, Side::Extra, Side::Out];
    assert_eq!(asked(SOUND, Some(sides.clone()), None).1, [later]);
    sides[2] = Side::Out;
    assert_eq!(asked(SOUND, Some(sides), Some(CardKind::Reversed)).1, [later]);
    // One the first card can ask has the first's, as ever.
    let (front, answers) = asked("Which pet?", None, None);
    assert!(front.contains("Which pet?"), "{front}");
    assert_eq!(answers, [first]);
}

/// What a front asks says whose answers it has: not which layout of the
/// type's it came from.
#[test]
fn a_front_takes_the_answers_of_the_card_that_asks_it() {
    let fields = ["Audio", "Word", "Meaning"];
    let note = [SOUND, "inu", "dog"];
    let whose = |cards: &[(&str, &str)], ords: &[u32]| {
        let (_, front, _, answers) = one(&fields, cards, &note, ords);
        assert_eq!(front, "inu", "{cards:?}");
        answers
    };
    let later = [(PromptKey::Front, 1)];
    // The word beside its sound, as every card's question at once is too.
    let typed = [("{{Audio}}{{type:Meaning}}", "{{Word}}"), ("{{Word}}{{Audio}}{{type:Meaning}}", "")];
    assert_eq!(whose(&typed, &[0, 1]), later);
    let three = [
        ("{{Audio}}", "{{Word}}{{Meaning}}"),
        ("{{Word}}{{Audio}}", "{{Meaning}}"),
        ("{{Audio}} {{Word}}", "{{Meaning}}"),
    ];
    assert_eq!(whose(&three, &[0, 1, 2]), later);
    // A first card that asks what another has typed.
    let turned = [("{{Meaning}}", "{{Word}}"), ("{{Word}}{{type:Meaning}}", "{{Meaning}}")];
    assert_eq!(whose(&turned, &[0, 1]), later);
    // One that asks it alone, before one that asked it with a sound.
    let beside =
        [("{{Audio}}{{Word}}", "{{Meaning}}"), ("{{Word}}", "{{Meaning}}"), ("{{Audio}}", "{{Meaning}}")];
    assert_eq!(whose(&beside, &[0, 1, 2]), later);
    // Of two that ask it, the one the note has.
    let optional = [
        ("{{Audio}}", "{{Word}}"),
        ("{{#Extra}}{{Word}}{{/Extra}}", "{{Meaning}}"),
        ("{{Word}}", "{{Meaning}}"),
    ];
    assert_eq!(whose(&optional, &[0, 2]), [(PromptKey::Front, 2)]);
    // Where none it has asks it, the first's, as for a type of one card.
    let plain = [("{{Audio}}", "{{Word}}"), ("{{Word}}", "{{Meaning}}"), ("{{Meaning}}", "{{Word}}")];
    assert_eq!(whose(&plain, &[0, 2]), [(PromptKey::Front, 0)]);
}

/// Of a note with these fields and cards, all made, what the choices make.
fn chosen(fields: &[&str], cards: &[(&str, &str)], note: &[&str], choices: Choices) -> Came {
    let ords: Vec<u32> = (0..).take(cards.len()).collect();
    came(&plan::build(&package(fields, cards, &[(note, &ords)]), &HashMap::new(), choices, NOW)).remove(0)
}

#[test]
fn a_side_a_person_gives_a_card_has_the_answers_of_the_card_that_asks_it() {
    let fields = ["Audio", "Word", "Meaning"];
    let listened = [("{{Audio}}", "{{Word}} {{Meaning}}"), ("{{Word}}", "{{Meaning}}")];
    // A front given to one that lacked it: no card asked its back.
    let mut choices = Choices { asks: true, ..Choices::default() };
    let settle = Settle::Keep(Fill { front: Some(With::Field(1)), back: None });
    let alone = Alone { why: SkipWhy::EmptyFront, settle, held: None };
    choices.settled.insert("anki:g1".into(), alone);
    let came = chosen(&fields, &listened, &[SOUND, "inu", "dog"], choices);
    assert_eq!(came, (CardKind::Reversed, "inu".into(), "dog".into(), vec![(PromptKey::Front, 1)]));

    // A reversed type's sides turned round take their answers with them.
    let mut choices = Choices::default();
    choices.fields.insert("8".into(), vec![Side::Back, Side::Front]);
    let both = [("{{Word}}", "{{Meaning}}"), ("{{Meaning}}", "{{Word}}")];
    let (_, front, _, answers) = chosen(&["Word", "Meaning"], &both, &["inu", "dog"], choices);
    assert_eq!((front.as_str(), answers), ("dog", vec![(PromptKey::Back, 0), (PromptKey::Front, 1)]));

    // Made a cloze, its first blank asks what its front did.
    let mut choices = Choices::default();
    choices.decks.insert(vec![], RowChoice { kind: Some(CardKind::Cloze), ..RowChoice::default() });
    let three = [("{{Audio}}", "{{Word}}"), ("{{Word}}", "{{Meaning}}"), ("{{Meaning}}", "{{Word}}")];
    let came = chosen(&fields, &three, &[SOUND, "{{c1::inu}} runs", "dog"], choices);
    assert_eq!((came.0, came.3), (CardKind::Cloze, vec![(PromptKey::Cloze(NonZeroU16::MIN), 1)]));
    // Whatever that blank's number.
    let mut choices = Choices::default();
    choices.decks.insert(vec![], RowChoice { kind: Some(CardKind::Cloze), ..RowChoice::default() });
    let came = chosen(&fields, &three, &[SOUND, "{{c3::inu}} runs", "dog"], choices);
    assert_eq!(came.3, [(PromptKey::Cloze(NonZeroU16::new(3).unwrap()), 1)]);
}

/// A card that keeps its own fields may ask what this file's note no longer
/// would: the last answer it took says which card it follows.
#[test]
fn a_card_here_goes_on_with_the_answers_it_follows() {
    let fields = ["Picture", "Term", "Definition"];
    let mut package =
        package(&fields, &[SEEN, TERM, TURNED], &[(&["<img src=\"a.png\">", "leaf", "green"], &[0, 1, 2])]);
    // Each card is answered again, some time later.
    let later = 1_000;
    let again: Vec<_> =
        package.reviews.iter().map(|r| SourceReview { at_ms: r.at_ms + later, ..*r }).collect();
    package.reviews.extend(again);
    let took_with = |package: &Package, answers_to: i64, version: i64, front: Option<&str>, now: Choices| {
        let mut state = here(CardKind::Basic, answers_to, PromptKey::Front, version);
        state.shows = front.map(|front| [front.to_string(), "edited".to_string()]);
        let known = HashMap::from([("anki:g1".to_string(), state)]);
        let plan = plan::build(package, &known, now, NOW);
        let of = |c: &plan::PlannedCard| {
            assert!(!c.card.take_fields);
            c.card.reviews.iter().map(|r| r.at_ms - ANSWERED).collect::<Vec<_>>()
        };
        plan.cards.iter().map(of).collect::<Vec<_>>().concat()
    };
    let took = |package: &Package, answers_to, version| {
        took_with(package, answers_to, version, None, Again::Update.into())
    };
    // Exported again without its pictures, or with the first question lost
    // since: the picture is still what the card here asks.
    assert_eq!(took(&package, ANSWERED, 5), [later]);
    assert_eq!(took(&package, 0, 5), [0, later]);
    package.notes[0].fields[0] = SOUND.into();
    assert_eq!(took(&package, ANSWERED, 4), [later]);
    assert_eq!(took(&package, 0, 4), [0, later]);
    // Unless it reads as the second card's question.
    let turned = || sided(&[Side::Out, Side::Back, Side::Front]);
    for now in [Again::Update.into(), turned()] {
        assert_eq!(took_with(&package, 0, 4, Some("leaf"), now), [1, later + 1]);
    }
    assert_eq!(took_with(&package, 0, 4, Some("green"), turned()), [2, later + 2]);
    assert_eq!(took_with(&package, 0, 4, Some("bark"), Again::Update.into()), [0, later]);
    assert_eq!(took(&package, 0, 5), [1, later + 1]);
    // One that came in as the second card goes on as that.
    assert_eq!(took(&package, ANSWERED + 1, 4), [later + 1]);
    // One made of this very note asks the second card's question, whoever's
    // answers it was first given.
    assert_eq!(took(&package, ANSWERED, 5), [1, later + 1]);
    // And one a person gave another front keeps to that card.
    package.notes[0].fields[0] = "What is it?".into();
    assert_eq!(took(&package, ANSWERED + 2, 5), [later + 2]);
}

/// A card never answered goes by the file's note, though that has changed
/// since, where the first card asks its front.
#[test]
fn a_card_here_without_answers_keeps_the_card_that_asks_its_back() {
    let cards = [("{{Word}}", "{{Meaning}}"), ("{{Audio}}", "{{Word}}"), ("{{Meaning}}", "{{Word}}")];
    let package = package(&["Audio", "Word", "Meaning"], &cards, &[(&[SOUND, "inu", "dog"], &[0, 1, 2])]);
    let state = here(CardKind::Reversed, 0, PromptKey::Front, 4);
    let known = HashMap::from([("anki:g1".to_string(), state)]);
    let (_, _, _, answers) = came(&plan::build(&package, &known, Again::Update, NOW)).remove(0);
    assert_eq!(answers, [(PromptKey::Front, 0), (PromptKey::Back, 2)]);
}

/// The last answer a card took was to one of its sides, and says whose
/// answers go to that side.
#[test]
fn each_side_of_a_card_here_goes_on_with_the_card_it_follows() {
    use CardKind::{Basic, Reversed, Typed};
    use PromptKey::{Back, Front};
    let took = |package: &Package, kind: CardKind, last: (u32, PromptKey)| {
        let mut package = package.clone();
        let later = |r: &SourceReview| SourceReview { at_ms: r.at_ms + 1_000, ..*r };
        package.reviews = package.reviews.iter().flat_map(|r| [*r, later(r)]).collect();
        // Each was answered once by the time it came in, the last of them last.
        let last_at = ANSWERED + i64::from(last.0);
        let known = HashMap::from([("anki:g1".to_string(), here(kind, last_at, last.1, 5))]);
        let plan = plan::build(&package, &known, Again::Update, NOW);
        let (_, _, _, answers) = came(&plan).remove(0);
        answers
            .into_iter()
            .filter(|(_, at)| *at >= 1_000)
            .map(|(key, at)| (key, at - 1_000))
            .collect::<Vec<_>>()
    };
    let both = [("{{Word}}", "{{Meaning}}"), ("{{Meaning}}", "{{Word}}")];
    let both = package(&["Word", "Meaning"], &both, &[(&["inu", "dog"], &[0, 1])]);
    assert_eq!(took(&both, Reversed, (1, Back)), [(Front, 0), (Back, 1)]);
    // Made another kind here since: its front is still the first card's.
    for kind in [Basic, Typed] {
        assert_eq!(took(&both, kind, (1, Back)), [(Front, 0)], "{kind:?}");
    }
    // One whose sides a person turned round stays so, whichever was last.
    for last in [(1, Front), (0, Back)] {
        assert_eq!(took(&both, Reversed, last), [(Back, 0), (Front, 1)], "{last:?}");
    }
    // One asked back by the third card, as a person chose, keeps both.
    let three = [("{{Word}}", "{{Meaning}}"), ("{{Example}}", "{{Word}}"), ("{{Meaning}}", "{{Word}}")];
    let fields = ["Word", "Example", "Meaning"];
    let three = package(&fields, &three, &[(&["inu", "inu da", "dog"], &[0, 1, 2])]);
    assert_eq!(took(&three, Reversed, (2, Back)), [(Front, 0), (Back, 2)]);
    // One whose front a person chose, of a type asked as a later card's: only
    // a first question of nothing but a sound gives way to that one's.
    let typed = [("{{Word}}", "{{Meaning}}"), ("{{Meaning}}{{type:Word}}", "{{Word}}")];
    let typed = package(&["Word", "Meaning"], &typed, &[(&["inu", "dog"], &[0, 1])]);
    assert_eq!(took(&typed, Typed, (0, Front)), [(Front, 0)]);
    assert_eq!(took(&typed, Typed, (1, Front)), [(Front, 1)]);
    // Never the same card on both sides.
    let hinted =
        [("{{Audio}}", "{{Word}}"), ("{{Word}}", "{{Meaning}}{{Hint}}"), ("{{Meaning}}", "{{Word}}")];
    let note: (&[&str], &[u32]) = (&[SOUND, "inu", "dog", "a pet"], &[0, 1, 2]);
    let hinted = package(&["Audio", "Word", "Meaning", "Hint"], &hinted, &[note]);
    assert_eq!(took(&hinted, Reversed, (1, Back)), [(Front, 0), (Back, 1)]);
    // A question made a cloze goes on with the blank it asks.
    let third = PromptKey::Cloze(NonZeroU16::new(3).unwrap());
    assert_eq!(took(&typed, CardKind::Cloze, (1, third)), [(third, 1)]);
    // Even when the answer it took last is no longer in the file.
    assert_eq!(took(&typed, CardKind::Cloze, (9, third)), [(third, 1)]);
    // One given its front by a person: no card asked its back.
    let heard = [("{{Audio}}", "{{Word}} {{Meaning}}"), ("{{Word}}", "{{Meaning}}")];
    let heard = package(&["Audio", "Word", "Meaning"], &heard, &[(&[SOUND, "inu", "dog"], &[0, 1])]);
    assert_eq!(took(&heard, Reversed, (1, Front)), [(Front, 1)]);
}

/// What a note's card takes of its answers when they come after it: it came
/// in with those of `held`, made with `then`, and all of them follow with
/// `now` chosen. Its pictures are stored by names of their own.
fn followed(package: &Package, held: &[SourceReview], then: Choices, now: Choices) -> Vec<(PromptKey, i64)> {
    followed_after(package, held, then, now, |_, _| ())
}

/// As [`followed`], for a card something was done to since.
fn followed_after(
    package: &Package,
    held: &[SourceReview],
    then: Choices,
    now: Choices,
    done: impl FnOnce(&mut Library, CardId),
) -> Vec<(PromptKey, i64)> {
    let mut lib = Library::open_in_memory(Box::new(ManualClock::new(NOW))).unwrap();
    let first = Package { reviews: held.to_vec(), ..package.clone() };
    let plan = plan::build(&first, &HashMap::new(), then, NOW);
    let mut cards: Vec<_> = plan.cards.into_iter().map(|c| c.card).collect();
    for card in &mut cards {
        for side in [&mut card.new.front, &mut card.new.back] {
            for (name, hash) in [("d.png", "d1"), ("e.png", "e1")] {
                *side = side.replace(name, &format!("media/{}.png", hash.repeat(32)));
            }
        }
    }
    let batch = ImportBatch { collection: ImportCollection::New("Words".into()), cards, started_ms: NOW };
    lib.import_batch(&batch).unwrap();
    let card = lib.sources("anki:").unwrap()["anki:g1"].card;
    done(&mut lib, card);
    let plan = plan::build(package, &lib.sources("anki:").unwrap(), now, NOW);
    assert!(plan.cards.iter().all(|c| !c.card.take_fields));
    came(&plan).into_iter().flat_map(|c| c.3).collect()
}

/// These fields' sides chosen for the type.
fn sided(sides: &[Side]) -> Choices {
    Choices { again: Again::Update, fields: [("8".to_string(), sides.to_vec())].into(), ..Choices::default() }
}

/// Where no answer says which card each side follows, the card's front does.
#[test]
fn a_card_turned_round_goes_on_so_when_no_answer_says_it() {
    use PromptKey::{Back, Front};
    let as_file = || Choices { again: Again::Update, ..Choices::default() };
    let turned = || sided(&[Side::Back, Side::Front]);
    let both = [("{{Word}}", "{{Meaning}}"), ("{{Meaning}}", "{{Word}}")];
    let words = package(&["Word", "Meaning"], &both, &[(&["inu", "dog"], &[0, 1])]);
    let round = [(Back, 0), (Front, 1)];
    let straight = [(Front, 0), (Back, 1)];
    // Never answered when it came in, whatever is chosen now.
    assert_eq!(followed(&words, &[], turned(), turned()), round);
    assert_eq!(followed(&words, &[], turned(), as_file()), round);
    assert_eq!(followed(&words, &[], as_file(), as_file()), straight);
    assert_eq!(followed(&words, &[], as_file(), turned()), straight, "it keeps the sides it has");
    // Last answered in the future, and so held at another time.
    let ahead = NOW + 1_000;
    let mut later = words.clone();
    later.reviews.iter_mut().for_each(|r| r.at_ms += ahead + 1_000 - ANSWERED);
    let held: Vec<_> = words.reviews.iter().map(|r| SourceReview { at_ms: ahead, ..*r }).collect();
    let at = |took: Vec<(PromptKey, i64)>| {
        took.into_iter().map(|(key, at)| (key, at - (ahead + 1_000 - ANSWERED))).collect::<Vec<_>>()
    };
    for last in &held {
        assert_eq!(at(followed(&later, &[*last], turned(), as_file())), round);
        assert_eq!(at(followed(&later, &[*last], as_file(), as_file())), straight);
    }
    // With a picture in its front, stored by another name.
    let seen = package(&["Word", "Meaning"], &both, &[(&["inu", "dog <img src=\"d.png\">"], &[0, 1])]);
    assert_eq!(followed(&seen, &[], turned(), as_file()), round);
    // Of three cards, the front chosen from another.
    let three = [("{{Word}}", "{{Meaning}}"), ("{{Example}}", "{{Meaning}}"), ("{{Meaning}}", "{{Word}}")];
    let three = package(&["Word", "Example", "Meaning"], &three, &[(&["inu", "inu da", "dog"], &[0, 1, 2])]);
    let example_front = || sided(&[Side::Out, Side::Front, Side::Back]);
    assert_eq!(followed(&three, &[], example_front(), example_front()), [(Front, 1)]);
    // Only its back chosen from another since: it keeps the one it has.
    let asked_back = [("{{Word}}", "{{Meaning}}"), ("{{Example}}", "{{Word}}"), ("{{Meaning}}", "{{Word}}")];
    let asked_back =
        package(&["Word", "Example", "Meaning"], &asked_back, &[(&["inu", "inu da", "dog"], &[0, 1, 2])]);
    let reversed = |sides: &[Side]| {
        let mut choices = sided(sides);
        choices.decks.insert(vec![], RowChoice { kind: Some(CardKind::Reversed), ..RowChoice::default() });
        choices
    };
    let (meaning, example) = ([Side::Front, Side::Out, Side::Back], [Side::Front, Side::Back, Side::Out]);
    for (then, back) in [(&meaning, 2), (&example, 1)] {
        for now in [&meaning, &example] {
            let took = followed(&asked_back, &[], reversed(then), reversed(now));
            assert_eq!(took, [(Front, 0), (Back, back)], "{then:?} then {now:?}");
        }
    }
    // A back of two fields, with only one chosen since: the file's still.
    let joined = [
        ("{{Word}}", "{{Example}} {{Meaning}}"),
        ("{{Example}}", "{{Word}}"),
        ("{{Example}} {{Meaning}}", "{{Word}}"),
    ];
    let joined =
        package(&["Word", "Example", "Meaning"], &joined, &[(&["inu", "inu da", "dog"], &[0, 1, 2])]);
    let both_backs = [Side::Front, Side::Back, Side::Back];
    assert_eq!(followed(&joined, &[], reversed(&both_backs), reversed(&both_backs)), [(Front, 0), (Back, 2)]);
    assert_eq!(followed(&joined, &[], reversed(&both_backs), reversed(&example)), [(Front, 0), (Back, 2)]);
    // Its back edited here besides, the file's before what is chosen since.
    let edit_back = |lib: &mut Library, card| {
        lib.edit_card(card, vec![CardField::Back("a dog, inu".into())]).unwrap();
    };
    let took = followed_after(&joined, &[], reversed(&both_backs), reversed(&example), edit_back);
    assert_eq!(took, [(Front, 0), (Back, 2)]);
    // Two fields that read the same are one for each side.
    let same = [("{{Word}}", "{{Meaning}}"), ("{{Example}}", "{{Word}}"), ("{{Meaning}}", "{{Word}}")];
    let same = package(&["Word", "Example", "Meaning"], &same, &[(&["inu", "inu", "dog"], &[0, 1, 2])]);
    assert_eq!(followed(&same, &[], reversed(&example), reversed(&meaning)), [(Front, 0), (Back, 1)]);
    // One whose back alone was edited here still asks what it did.
    let edit = |lib: &mut Library, card| {
        lib.edit_card(card, vec![CardField::Back("a dog, inu".into())]).unwrap();
    };
    assert_eq!(followed_after(&words, &[], turned(), as_file(), edit), round);
    // A question made a cloze goes on with the blank it asks.
    let mut cloze = as_file();
    cloze.decks.insert(vec![], RowChoice { kind: Some(CardKind::Cloze), ..RowChoice::default() });
    let third = PromptKey::Cloze(NonZeroU16::new(3).unwrap());
    let hides = package(&["Word", "Meaning"], &both, &[(&["{{c3::inu}} runs", "dog"], &[0, 1])]);
    assert_eq!(followed(&hides, &[], cloze, as_file()), [(third, 0)]);
    // Or one whose front was chosen where nothing now says so.
    assert_eq!(followed(&three, &[], example_front(), as_file()), [(Front, 1)]);
    assert_eq!(followed_after(&three, &[], example_front(), as_file(), edit), [(Front, 1)]);
    // Its front alone is known: a card that asks more than that isn't its own.
    let more = [("{{C}}", "{{A}}"), ("{{D}}", "{{C}} {{D}}"), ("{{B}} {{C}}", "{{A}}")];
    let more = package(&["A", "B", "C", "D"], &more, &[(&["one", "two", "three", "four"], &[0, 1, 2])]);
    let second = sided(&[Side::Out, Side::Front, Side::Back, Side::Back]);
    assert_eq!(followed_after(&more, &[], second, as_file(), edit_back), [(Front, 0)]);
    // Nor is one that asks with another picture.
    let seen = [("{{A}}", "{{B}}"), ("{{B}}", "{{A}}")];
    let note = ["a cat <img src=\"d.png\">", "<img src=\"d.png\">", "<img src=\"e.png\">"];
    let mut seen = package(&["A", "B", "C"], &seen, &[(&note, &[0, 1])]);
    for (entry, name) in [("0", "d.png"), ("1", "e.png")] {
        seen.media.insert(name.into(), MediaEntry { entry: entry.into(), size: 9 });
    }
    let mut third = sided(&[Side::Back, Side::Out, Side::Front]);
    third.decks.insert(vec![], RowChoice { kind: Some(CardKind::Basic), ..RowChoice::default() });
    assert_eq!(followed(&seen, &[], third, as_file()), [(Front, 0)]);
    // Only the second card is in the file, as when it is in another deck.
    let lone = package(&["Word", "Meaning"], &both, &[(&["inu", "dog"], &[1])]);
    assert_eq!(followed(&lone, &[], turned(), as_file()), [(Front, 1)]);
    // Two sides that read the same don't say which is which: it goes by what
    // is chosen for the file, kept from its last import.
    let alike = package(&["Word", "Meaning"], &both, &[(&["inu", "inu"], &[0, 1])]);
    assert_eq!(followed(&alike, &[], turned(), turned()), round);
    assert_eq!(followed(&alike, &[], as_file(), as_file()), straight);
}

/// A card here that took a version of its note, edited since, and its
/// source's answers up to a time.
fn here(kind: CardKind, answers_to: i64, answered: PromptKey, version: i64) -> kata_core::store::SourceState {
    kata_core::store::SourceState {
        card: CardId::new(),
        kind,
        collection: None,
        path: vec![].into(),
        decks: vec![].into(),
        version,
        answers_to,
        answered: (answers_to > 0).then_some(answered),
        shows: None,
        edited_since: true,
        deleted: false,
        tags: vec![],
        asks: vec![],
        undone: HashSet::default(),
        held: HeldAnswers::default(),
    }
}

#[test]
fn a_note_the_first_card_gives_no_answer_is_told_as_another_card_tells_it() {
    let cards = [("{{Term}}{{Picture}}", ""), TURNED, SEEN];
    let (_, front, back, answers) = one(&TERMS, &cards, &["", "leaf", "green"], &[0, 1]);
    assert_eq!((front.as_str(), back.as_str(), answers), ("leaf", "green", vec![(PromptKey::Front, 0)]));
    // One card asking all it has says nothing back, whichever way it's read.
    let (_, front, back, _) = one(&TERMS, &[("{{Term}}", "{{Picture}}")], &["", "leaf", "green"], &[0]);
    assert_eq!((front.as_str(), back.as_str()), ("leaf", ""));
}

#[test]
fn a_first_field_told_with_the_answer_is_asked_only_where_part_of_the_question_is_lost() {
    let fields = ["Word", "Audio", "Hint", "Meaning"];
    let back = "{{Word}}<hr>{{Meaning}}";
    let sides = |front: &str, note: &[&str]| {
        let (_, front, back, _) = one(&fields, &[(front, back)], note, &[0]);
        (front, back)
    };
    let asked = "{{Audio}}<i>{{Hint}}</i>";
    let told = ("a pet".to_string(), "inu\n\n**Meaning**\n\ndog".to_string());
    assert_eq!(sides(asked, &["inu", "", "a pet", "dog"]), told);
    // Words beside a sound are still asked, and its length alone isn't.
    assert_eq!(sides("{{Audio}}", &["inu", "Which pet? [sound:a.mp3]", "", "dog"]).0, "Which pet?");
    let lost = ["[sound:a.mp3]", "[sound:a.mp3] 0:03", "<img src=\"gone.png\">", "<img src=\"a.bmp\">"];
    for lost in lost {
        let (front, back) = sides(asked, &["inu", lost, "noun", "dog"]);
        assert!(
            front.starts_with("inu") && front.contains("noun") && back == "dog",
            "{lost}: {front} {back}"
        );
    }
    // An address is words too, and so is maths and a table kept as HTML.
    for words in
        ["https://example.com/x", "\\(x^2\\)", "<table><tr><td colspan=\"2\">Which?</td></tr></table>"]
    {
        let (front, back) = sides("{{Audio}}", &["inu", &format!("{words} {SOUND}"), "", "dog"]);
        assert!(!front.contains("inu") && back.contains("inu") && back.contains("dog"), "{front} {back}");
    }
    // Spoken by the source, a word is asked as if it were shown.
    let (front, back) = sides("{{Hint}} {{tts ja_JP voices=Kyoko:Word}}", &["inu", "", "N5", "dog"]);
    assert!(front.contains("inu") && back == "dog", "{front} {back}");
}

#[test]
fn a_question_with_no_letters_beside_its_sound_never_takes_an_answer() {
    let cards = [("{{Number}}", "{{Reading}}<br>{{Meaning}}")];
    for asked in ["42", "7 × 8 = ?", "7:45", "🐶"] {
        let sounded = format!("{asked} {SOUND}");
        let (_, front, back, _) =
            one(&["Number", "Reading", "Meaning"], &cards, &[&sounded, "yon", "forty-two"], &[0]);
        assert_eq!(front, asked);
        assert!(back.contains("yon") && back.contains("forty-two"), "{back}");
    }
}

#[test]
fn a_question_kata_cant_show_whole_gives_way_to_one_that_tells_no_answer() {
    let fields = ["Word", "Meaning", "Class", "Audio"];
    let typed = [
        ("{{Audio}} {{Class}} {{type:Word}}", "{{Word}} {{Meaning}}"),
        ("{{Meaning}} {{Class}} {{type:Word}}", "{{Word}}"),
    ];
    for lost in [SOUND, "<img src=\"gone.png\">", "<audio src=\"a.mp3\"></audio>"] {
        let (_, front, back, _) = one(&fields, &typed, &["inu", "dog", "noun", lost], &[0, 1]);
        assert!(front.contains("dog") && front.contains("noun") && back == "inu", "{front} {back}");
        assert!(!front.contains("inu"), "{front}");
        // The same of one card alone, whose first field is all there is.
        let (_, front, back, _) = one(
            &fields,
            &[("{{Audio}} {{Class}}", "{{Word}}<br>{{Meaning}}")],
            &["inu", "dog", "noun", lost],
            &[0],
        );
        assert!(front.contains("inu") && back == "dog", "{front} {back}");
    }
    // Where every answer would be asked at once, the first card's words do.
    let many =
        [("{{Word}} {{Audio}}", "{{Meaning}}"), ("{{Meaning}}", "{{Word}}"), ("{{Audio}}", "{{Word}}")];
    let (_, front, back, _) = one(&fields, &many, &["inu", "dog", "", SOUND], &[0, 1, 2]);
    assert_eq!((front.as_str(), back.as_str()), ("inu", "dog"));
}

#[test]
fn a_type_typed_on_a_later_card_keeps_the_answer_it_asks_for() {
    let cards = [("{{Word}}", "{{Meaning}}"), ("{{Meaning}}<br>{{type:Word}}", "{{Word}}")];
    let (kind, front, back, _) = one(&["Word", "Meaning"], &cards, &["inu", "a pet; a dog"], &[0, 1]);
    assert_eq!((kind, front.as_str(), back.as_str()), (CardKind::Typed, "a pet; a dog", "inu"));
    // And one only ever typed is still told.
    let cards =
        [("{{Country}} {{type:Capital}}", "{{FrontSide}}"), ("{{Country}} {{type:River}}", "{{FrontSide}}")];
    let note: (&[&str], &[u32]) = (&["France", "Paris", "Seine"], &[0, 1]);
    let new = planned(&package(&["Country", "Capital", "River"], &cards, &[note])).cards.remove(0).card.new;
    assert_eq!((new.front.as_str(), new.back.as_str(), new.extra.as_str()), ("France", "Paris", "Seine"));
}

#[test]
fn a_question_of_things_kata_drops_is_no_question() {
    let fields = ["Word", "Diagram", "Meaning"];
    let cards = [("{{Diagram}}", "{{Word}}<br>{{Meaning}}")];
    for dropped in ["<svg><text>A</text></svg>", "<SVG><text>A</text></SVG>", "<button>Play</button>"] {
        let (_, front, back, _) = one(&fields, &cards, &["inu", dropped, "dog"], &[0]);
        assert_eq!((front.as_str(), back.as_str()), ("inu", "dog"), "{dropped}");
    }
}

#[test]
fn a_mark_left_beside_a_sound_gives_way_to_a_card_that_asks_in_words() {
    let fields = ["Word", "Audio", "Meaning"];
    let cards =
        [("{{Audio}}", "{{Word}}<br>{{Meaning}}"), ("{{Word}}", "{{Meaning}}"), ("{{Meaning}}", "{{Word}}")];
    for mark in ["", " 0:03", ".", "&#x200b;", " 🔊", "\u{3164}."] {
        let (_, front, back, _) =
            one(&fields, &cards, &["inu", &format!("{SOUND}{mark}"), "dog"], &[0, 1, 2]);
        assert!(front == "inu" && back.contains("dog"), "{mark:?}: {front} {back}");
    }
    // A number is an answer, with its sound or without.
    for number in ["42", "42 [sound:a.mp3]"] {
        let (_, front, back, _) =
            one(&["Number", "Word"], &[("{{Word}}", "{{Number}}")], &[number, "forty-two"], &[0]);
        assert_eq!((front.as_str(), back.as_str()), ("forty-two", "42"));
    }
}

/// A picture is there to ask with just when the card would show it.
#[test]
fn a_picture_asks_only_where_the_card_shows_it() {
    let fields = ["Word", "Picture", "Meaning"];
    let card = [("{{Picture}}", "{{Word}}<br>{{Meaning}}")];
    let sides = |picture: &str| {
        let mut package = package(&fields, &card, &[(&["leaf", picture, "green"], &[0])]);
        package.media.insert("ok.png".into(), MediaEntry { entry: "0".into(), size: 9 });
        let plan = planned(&package);
        assert_eq!(plan.skipped, [], "{picture}");
        came(&plan).remove(0)
    };
    for hidden in [
        "<!-- <img src=\"ok.png\"> -->",
        "<button><img src=\"ok.png\"></button>",
        "<noscript><img src=\"ok.png\"></noscript>",
        "<img src=\"data:image/png;base64,\">",
        "\u{feff}",
        "\u{200b}",
        "&#8203;&shy;&lrm;",
        // Letters by their kind, though they leave no mark.
        "\u{3164}",
        "\u{115f}\u{1160}",
        "\u{ffa0}",
        "<ul><li></li></ul>",
        "<h1></h1>",
        "<blockquote></blockquote>",
        "<table><tr><td></td></tr></table>",
        "<hr>",
    ] {
        let (_, front, back, _) = sides(hidden);
        assert!(front.starts_with("leaf") && back == "green", "{hidden}: {front} {back}");
    }
    for lost in [
        "<img src=\"image (1).png\">",
        "<img src=\"https://example.com/File_(x).png\">",
        "<img alt=\"a](b\" src=\"gone.png\">",
        "<a href=\"https://example.com/leaf\"><img src=\"gone.png\"></a>",
    ] {
        let (_, front, back, _) = sides(lost);
        assert!(front.starts_with("leaf") && back == "green", "{lost}: {front} {back}");
    }
    for shown in [
        "<img src=\"ok.png\">",
        "<IMG SRC=\"ok.png\">",
        "<img src = 'ok.png'>",
        "<img data-src=\"x.png\" src=\"ok.png\">",
        "<img alt=\"a > b\" src=\"ok.png\">",
    ] {
        let (_, front, back, _) = sides(shown);
        assert!(front.contains("(ok.png)") && !front.contains("leaf"), "{shown}: {front}");
        assert!(back.contains("leaf") && back.contains("green"), "{shown}: {back}");
    }
    // Words beside a lost picture still ask, in a table kept as HTML too.
    for words in ["Which tree?", "<table><tr><td colspan=\"2\">Which tree?</td></tr></table>"] {
        let (_, front, back, _) = sides(&format!("{words}<img src=\"gone.png\">"));
        assert!(front.contains("Which tree?") && !front.contains("leaf"), "{words}: {front}");
        assert!(back.contains("leaf") && back.contains("green"), "{words}: {back}");
    }
    // Text in such a table that looks like a tag or a list is text.
    for text in ["&lt;div&gt;", "+", "1."] {
        let (_, front, back, _) = sides(&format!("<table><tr><td colspan=\"2\">{text}</td></tr></table>"));
        assert!(!front.contains("leaf") && back.contains("leaf"), "{text}: {front} {back}");
    }
}

#[test]
fn an_answer_to_type_in_is_all_its_back_holds() {
    let cards = [("{{Question}}<br>{{type:Answer}}", "{{Topic}}<hr>{{Answer}}")];
    let fields = ["Topic", "Question", "Answer"];
    let note: (&[&str], &[u32]) = (&["Geography", "Capital of France?", "Paris"], &[0]);
    let plan = planned(&package(&fields, &cards, &[note]));
    let new = &plan.cards[0].card.new;
    assert_eq!((new.front.as_str(), new.back.as_str()), ("Capital of France?", "Paris"));
    assert_eq!((new.kind, new.extra.as_str()), (CardKind::Typed, "Geography"));
}

#[test]
fn a_types_fields_are_said_to_be_where_most_of_its_notes_have_them() {
    let fields = ["Word", "Audio", "Meaning", "Difficulty"];
    let cards = [("{{Audio}}", "{{Word}} {{Meaning}} {{Difficulty}}")];
    let heard: (&[&str], &[u32]) = (&["inu", SOUND, "dog", "hard"], &[0]);
    let asked: (&[&str], &[u32]) = (&["neko", "Which pet?", "cat", "easy"], &[0]);
    let package = package(&fields, &cards, &[asked, heard, heard]);
    let index = Index::new(&package);
    let made = |choices: &Choices| {
        let plan = plan::build_with(&package, &index, &HashMap::new(), choices, NOW);
        let sides: Vec<Side> = plan.types[0].fields.iter().map(|(_, side)| *side).collect();
        (sides, came(&plan).into_iter().map(|c| (c.1, c.2)).collect::<Vec<_>>())
    };
    let (mut sides, notes) = made(&Choices::default());
    assert_eq!(sides, [Side::Front, Side::Front, Side::Back, Side::Tags]);
    assert_eq!(notes[1], ("inu".into(), "dog".into()));
    // So choosing another for one of them does what it says.
    sides[0] = Side::Out;
    sides[2] = Side::Front;
    let mut choices = Choices::default();
    choices.fields.insert("8".into(), sides.clone());
    let (said, notes) = made(&choices);
    assert_eq!((said, &notes[1]), (sides, &("dog".into(), String::new())));
}

#[test]
fn a_card_heard_asks_with_its_first_answer_if_another_is_left_to_tell() {
    let cards = [("{{Sound}}", "{{Word}}<hr>{{Meaning}}")];
    let fields = ["Sound", "Word", "Meaning"];
    let (_, front, back, answers) = one(&fields, &cards, &[SOUND, "sap", "what a leaf carries"], &[0]);
    assert_eq!((front.as_str(), back.as_str()), ("sap", "what a leaf carries"));
    assert_eq!(answers, [(PromptKey::Front, 0)]);
    // With one answer, or an answer to be typed, it would ask what it tells.
    let left_out = |cards: &[(&str, &str)], note: &[&str]| {
        let plan = planned(&package(&fields, cards, &[(note, &[0])]));
        assert_eq!((plan.cards.len(), plan.skipped), (0, vec![(SkipWhy::EmptyFront, 1)]));
    };
    left_out(&cards, &[SOUND, "sap", ""]);
    left_out(&[("{{Sound}}{{type:Word}}", "{{Word}}{{Meaning}}")], &[SOUND, "sap", "what a leaf carries"]);
}

#[test]
fn what_a_note_becomes_doesnt_turn_on_the_others_in_its_file() {
    let heard: (&[&str], &[u32]) = (&[SOUND, "inu"], &[0, 1]);
    let words: (&[&str], &[u32]) = (&["bird", "tori"], &[0, 1]);
    for cards in [vec![("{{Front}}", "{{Back}}")], vec![("{{Front}}", "{{Back}}"), ("{{Back}}", "{{Front}}")]]
    {
        let last =
            |notes: &[(&[&str], &[u32])]| came(&planned(&package(&["Front", "Back"], &cards, notes))).pop();
        let alone = last(&[words]).unwrap();
        assert_eq!((alone.1.as_str(), alone.2.as_str()), ("bird", "tori"));
        assert_eq!(last(&[heard, heard, heard, words]), Some(alone), "{cards:?}");
    }
}

#[test]
fn choosing_one_fields_side_leaves_the_others_where_they_were() {
    let fields = ["Picture", "Term", "Definition", "Source"];
    let package = package(&fields, &[SEEN, TERM, TURNED], &[(&["", "leaf", "green", "p. 4"], &[1, 2])]);
    let index = Index::new(&package);
    let mut choices = Choices::default();
    let look = |choices: &Choices| plan::preview(&package, &index, choices, 0).unwrap().new;
    let before = look(&choices);
    assert_eq!(before, planned(&package).cards[0].card.new);
    let mut sides: Vec<Side> = planned(&package).types[0].fields.iter().map(|(_, side)| *side).collect();
    sides[3] = Side::Extra;
    choices.fields.insert("8".into(), sides);
    let after = look(&choices);
    assert_eq!((&after.front, &after.back, after.extra.as_str()), (&before.front, &before.back, "p. 4"));
    let plan = plan::build_with(&package, &index, &HashMap::new(), &choices, NOW);
    assert_eq!(plan.cards[0].card.new, after);
}

/// A damaged or hostile field nested without end is still read.
#[test]
fn a_field_nested_very_deep_is_read() {
    let deep = format!("{} a!", ">".repeat(100_000));
    let stars = format!("{0}a!{0}", "*".repeat(100_000));
    for field in [deep.replace('>', "&gt;"), deep, stars] {
        for source in [SourceKind::Anki, SourceKind::Mochi] {
            let mut package = package(
                &["Word", "Notes", "Meaning"],
                &[("{{Notes}}", "{{Word}}<br>{{Meaning}}")],
                &[(&["leaf", &field, "green"], &[0])],
            );
            package.source = source;
            assert_eq!(came(&planned(&package)).len(), 1);
        }
    }
}
