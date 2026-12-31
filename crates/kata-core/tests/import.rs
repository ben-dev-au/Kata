// SPDX-License-Identifier: AGPL-3.0-or-later
//! Importing: batches that fold each prompt once, answers that keep their
//! own times, and the source and added marks that let a file come in again.

mod common;

use common::{HOUR_MS, T0, card, device_at, send};
use kata_core::day::Day;
use kata_core::event::{CardField, DeckField, EntityRef, SourceMark};
use kata_core::fold_count;
use kata_core::ids::{CardId, DeckId, PromptKey, PromptRef};
use kata_core::model::{CardKind, Grade, StudyMode};
use kata_core::store::{
    BatchReport, Cell, FileDecks, ImportBatch, ImportCard, ImportCollection, ImportReview, Library, PutBack,
    SourceState,
};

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

const DAY_MS: i64 = 24 * HOUR_MS;

/// A card from a file, new to the library, in the deck `Spanish`.
fn from_file(front: &str, guid: &str, version: i64) -> ImportCard {
    ImportCard {
        matched: None,
        take_fields: true,
        keep_edits: false,
        deck: vec!["Spanish".into()],
        here: Vec::new(),
        new: card(CardKind::Basic, front),
        source: Some(SourceMark { id: format!("anki:{guid}"), version }),
        added: None,
        suspended: false,
        reviews: Vec::new(),
    }
}

fn answer(at_ms: i64) -> ImportReview {
    ImportReview { key: PromptKey::Front, grade: Grade::Good, at_ms, duration_ms: 4_000 }
}

/// A first import into a new collection, started at `T0`.
fn first(lib: &mut Library, cards: Vec<ImportCard>) -> BatchReport {
    let batch = ImportBatch { collection: ImportCollection::New("Languages".into()), cards, started_ms: T0 };
    lib.import_batch(&batch).unwrap()
}

/// The file again: each card matched by its source, as the plan matches them.
fn again(lib: &mut Library, mut cards: Vec<ImportCard>, started_ms: i64) -> BatchReport {
    let known = lib.sources("anki:").unwrap();
    let mut collection = None;
    for c in &mut cards {
        if let Some(state) = known.get(&c.source.as_ref().unwrap().id) {
            c.matched = Some(state.card);
            collection = state.collection;
        }
    }
    let collection =
        collection.map_or_else(|| ImportCollection::New("Languages".into()), ImportCollection::Existing);
    lib.import_batch(&ImportBatch { collection, cards, started_ms }).unwrap()
}

fn source(lib: &Library, guid: &str) -> SourceState {
    lib.sources("anki:").unwrap().remove(&format!("anki:{guid}")).unwrap()
}

/// Every stored answer's time, oldest first.
fn answer_times(lib: &Library) -> Vec<i64> {
    let snapshot = lib.snapshot().unwrap();
    let table = snapshot.tables.into_iter().find(|t| t.name == "reviews").unwrap();
    let at = table.columns.iter().position(|c| c == "at").unwrap();
    let mut times: Vec<i64> = table
        .rows
        .iter()
        .map(|r| match r[at] {
            Cell::Integer(t) => t,
            ref other => panic!("an answer's time is {other:?}"),
        })
        .collect();
    times.sort_unstable();
    times
}

fn column(lib: &Library, table: &str, name: &str) -> Vec<Cell> {
    let snapshot = lib.snapshot().unwrap();
    let table = snapshot.tables.into_iter().find(|t| t.name == table).unwrap();
    let at = table.columns.iter().position(|c| c == name).unwrap_or_else(|| panic!("no column {name}"));
    table.rows.iter().map(|r| r[at].clone()).collect()
}

fn only_card(lib: &Library) -> CardId {
    source(lib, "g1").card
}

#[test]
fn a_batch_folds_each_prompt_once() {
    let (mut lib, _) = device_at(T0);
    let mut c = from_file("hola", "g1", 1);
    c.reviews = (0..60).map(|i| answer(T0 - 2 * DAY_MS + i * MINUTE_MS)).collect();
    let before = fold_count();
    let report = first(&mut lib, vec![c]);
    assert_eq!(fold_count() - before, 1, "60 answers to one prompt fold once");
    assert_eq!(report.reviews, 60);
    assert_eq!(schedule(&lib, PromptRef { card: only_card(&lib), key: PromptKey::Front }).reps, 60);
}

#[test]
fn an_import_keeps_answer_times() {
    let (mut lib, _) = device_at(T0);
    let mut c = from_file("hola", "g1", 1);
    c.reviews = vec![answer(T0 - 30 * DAY_MS), answer(T0 - 3 * DAY_MS)];
    first(&mut lib, vec![c]);
    assert_eq!(answer_times(&lib), [T0 - 30 * DAY_MS, T0 - 3 * DAY_MS]);
    let s = schedule(&lib, PromptRef { card: only_card(&lib), key: PromptKey::Front });
    assert_eq!(s.last_review_ms, Some(T0 - 3 * DAY_MS));
}

#[test]
fn an_answer_from_the_future_comes_in_once_whatever_the_kind() {
    let boxed = "Which?\n\n{{c1::image-occlusion:rect:left=.1:top=.1:width=.1:height=.1:oi=1}}";
    for (kind, front) in [(CardKind::Picture, boxed), (CardKind::Cloze, "A {{c1::word}}")] {
        let (mut lib, _) = device_at(T0);
        let mut c = from_file(front, "g1", 1);
        c.new.kind = kind;
        let key = PromptKey::cloze(1).unwrap();
        c.reviews = vec![ImportReview { key, ..answer(T0 + 120_000) }];
        assert_eq!(first(&mut lib, vec![c.clone()]).reviews, 1);
        for started_ms in [T0, T0 + 60_000, T0 + 180_000] {
            assert_eq!(source(&lib, "g1").to_take(&c.reviews), [], "{kind:?}");
            let taken = ImportCard { reviews: Vec::new(), ..c.clone() };
            assert_eq!(again(&mut lib, vec![taken], started_ms).reviews, 0, "{kind:?}");
        }
    }
}

#[test]
fn answers_from_the_future_move_to_the_start_in_order() {
    let (mut lib, _) = device_at(T0);
    let mut c = from_file("hola", "g1", 1);
    // Given out of order: a later answer first.
    c.reviews = vec![answer(T0 + 2 * DAY_MS), answer(T0 - DAY_MS), answer(T0 + DAY_MS)];
    c.reviews[0].grade = Grade::Easy;
    c.reviews[2].grade = Grade::Again;
    let report = first(&mut lib, vec![c]);
    assert_eq!(report.moved_from_future, 2);
    let times = answer_times(&lib);
    assert_eq!(times[0], T0 - DAY_MS);
    assert!(times[1] >= T0 && times[1] < times[2] && times[2] < T0 + 1_000, "{times:?}");
    // In their own order: Again (the earlier) before Easy, so Easy is last.
    let mut want = device_at(T0).0;
    let deck = want.create_deck("Deck", None).unwrap();
    let id = want.add_card(deck, card(CardKind::Basic, "hola")).unwrap();
    let p = PromptRef { card: id, key: PromptKey::Front };
    for (grade, at) in [(Grade::Good, T0 - DAY_MS), (Grade::Again, times[1]), (Grade::Easy, times[2])] {
        want.review_at(p, grade, StudyMode::Flip, 4_000, at).unwrap();
    }
    let got = schedule(&lib, PromptRef { card: only_card(&lib), key: PromptKey::Front });
    assert_eq!(got, schedule(&want, p));
}

#[test]
fn a_repeated_answer_comes_in_once() {
    let (mut lib, _) = device_at(T0);
    let mut c = from_file("hola", "g1", 1);
    c.reviews = vec![answer(T0 - DAY_MS), answer(T0 - DAY_MS)];
    let report = first(&mut lib, vec![c.clone()]);
    assert_eq!(report.reviews, 1);
    let report = again(&mut lib, vec![c], T0 + HOUR_MS);
    assert_eq!(report.reviews, 0);
    assert_eq!(answer_times(&lib), [T0 - DAY_MS]);
}

#[test]
fn importing_again_never_repeats_moved_answers() {
    let (mut lib, _) = device_at(T0);
    let mut c = from_file("hola", "g1", 1);
    c.reviews = vec![answer(T0 + DAY_MS), answer(T0 + 2 * DAY_MS)];
    first(&mut lib, vec![c.clone()]);
    again(&mut lib, vec![c], T0 + HOUR_MS);
    assert_eq!(answer_times(&lib).len(), 2);
    assert_eq!(source(&lib, "g1").answers_to, T0 + 2 * DAY_MS, "the source's own time");
}

/// Which side a card's last answer from its source was to, whatever was
/// answered here since.
#[test]
fn a_card_says_which_side_its_sources_last_answer_was_to() {
    let (mut lib, _) = device_at(T0);
    let to = |key, at_ms| ImportReview { key, ..answer(at_ms) };
    let (front, back) = (PromptKey::Front, PromptKey::Back);
    let came: [(&str, Vec<ImportReview>, Option<PromptKey>); 5] = [
        ("kfront", vec![to(back, T0 - 2 * DAY_MS), to(front, T0 - DAY_MS)], Some(front)),
        ("back", vec![to(front, T0 - 2 * DAY_MS), to(back, T0 - DAY_MS)], Some(back)),
        ("both", vec![to(back, T0 - DAY_MS), to(front, T0 - DAY_MS)], Some(front)),
        ("later", vec![to(front, T0 - DAY_MS), to(back, T0 + DAY_MS)], None),
        ("never", vec![], None),
    ];
    let card = |(guid, reviews, _): &(&str, Vec<ImportReview>, _)| {
        let mut c = from_file(guid, guid, 1);
        (c.new.kind, c.reviews) = (CardKind::Reversed, reviews.clone());
        c
    };
    first(&mut lib, came.iter().map(card).collect());
    for (guid, _, _) in &came {
        let prompt = PromptRef { card: source(&lib, guid).card, key: PromptKey::Front };
        lib.review_at(prompt, Grade::Good, StudyMode::Flip, 1, T0 + 60_000).unwrap();
    }
    for (guid, _, want) in &came {
        let state = source(&lib, guid);
        assert_eq!(state.answered, *want, "{guid}");
        // One that can't say has what it shows to go by.
        let shows = want.is_none().then(|| [(*guid).to_string(), "A".to_string()]);
        assert_eq!(state.shows, shows, "{guid}");
    }
}

#[test]
fn only_answers_past_the_mark_come_in() {
    let (mut lib, _) = device_at(T0);
    let mut c = from_file("hola", "g1", 1);
    c.reviews = vec![answer(T0 - 5 * DAY_MS)];
    first(&mut lib, vec![c.clone()]);
    c.reviews = vec![answer(T0 - 5 * DAY_MS), answer(T0 - 6 * DAY_MS), answer(T0 + HOUR_MS / 2)];
    let report = again(&mut lib, vec![c], T0 + HOUR_MS);
    assert_eq!(report.reviews, 1, "only the answer after the last one taken");
    assert_eq!(answer_times(&lib), [T0 - 5 * DAY_MS, T0 + HOUR_MS / 2]);
}

#[test]
fn a_matched_card_takes_the_files_fields_and_keeps_its_answers() {
    let (mut lib, _) = device_at(T0);
    let mut c = from_file("hola", "g1", 1);
    c.reviews = vec![answer(T0 - DAY_MS)];
    first(&mut lib, vec![c.clone()]);
    let id = only_card(&lib);
    lib.review_at(
        PromptRef { card: id, key: PromptKey::Front },
        Grade::Good,
        StudyMode::Flip,
        1,
        T0 + 60_000,
    )
    .unwrap();
    c.new.front = "¡hola!".into();
    c.source.as_mut().unwrap().version = 2;
    c.deck = vec!["Elsewhere".into()];
    let report = again(&mut lib, vec![c], T0 + HOUR_MS);
    assert_eq!((report.added, report.updated), (0, 1));
    let card = lib.card(id).unwrap().unwrap();
    assert_eq!(card.front, "¡hola!");
    let deck = lib.decks(&Day::utc(T0)).unwrap().into_iter().find(|d| d.id == card.deck).unwrap();
    assert_eq!(deck.name, "Spanish", "a matched card stays where it is");
    assert_eq!(answer_times(&lib).len(), 2, "the answer given here is kept");
    assert_eq!(source(&lib, "g1").version, 2);
}

#[test]
fn edited_since_import_is_seen() {
    let (mut lib, clock) = device_at(T0);
    let c = from_file("hola", "g1", 1);
    first(&mut lib, vec![c.clone()]);
    assert!(!source(&lib, "g1").edited_since);
    clock.advance(HOUR_MS);
    lib.edit_card(only_card(&lib), vec![CardField::Back("my own words".into())]).unwrap();
    assert!(source(&lib, "g1").edited_since);
    clock.advance(HOUR_MS);
    lib.edit_card(only_card(&lib), vec![CardField::Suspended(true)]).unwrap();
    again(&mut lib, vec![c], T0 + 3 * HOUR_MS);
    assert!(!source(&lib, "g1").edited_since, "taking the file's fields clears it");
}

#[test]
fn a_card_that_would_come_out_the_same_is_not_written() {
    let (mut lib, _) = device_at(T0);
    let (one, mut two) = (from_file("hola", "g1", 1), from_file("adiós", "g2", 1));
    first(&mut lib, vec![one.clone(), two.clone()]);
    let events = lib.snapshot().unwrap().tables.into_iter().find(|t| t.name == "field_clocks").unwrap();
    two.new.back = "read better".into();
    let report = again(&mut lib, vec![one.clone(), two], T0 + HOUR_MS);
    assert_eq!((report.added, report.updated), (0, 1));
    let after = lib.snapshot().unwrap().tables.into_iter().find(|t| t.name == "field_clocks").unwrap();
    let changed = after.rows.iter().filter(|r| !events.rows.contains(r)).count();
    assert_eq!(changed, 6, "five content fields and the mark, of the one card that differs");
    // The same words from a newer version of the note still move the mark.
    let mut newer = one;
    newer.source.as_mut().unwrap().version = 2;
    assert_eq!(again(&mut lib, vec![newer], T0 + 2 * HOUR_MS).updated, 1);
    assert_eq!(source(&lib, "g1").version, 2);
}

#[test]
fn a_card_that_keeps_your_edit_stays_marked() {
    let (mut lib, clock) = device_at(T0);
    let mut c = from_file("hola", "g1", 1);
    first(&mut lib, vec![c.clone()]);
    clock.advance(HOUR_MS);
    lib.edit_card(only_card(&lib), vec![CardField::Back("my own words".into())]).unwrap();
    c.take_fields = false;
    c.source.as_mut().unwrap().version = 2;
    c.reviews = vec![answer(T0 + 30 * 60_000)];
    let report = again(&mut lib, vec![c], T0 + 2 * HOUR_MS);
    assert_eq!(report.reviews, 1, "its answers still come in");
    let state = source(&lib, "g1");
    assert!(state.edited_since);
    assert_eq!(state.version, 1, "the source mark moves only with the fields");
    assert_eq!(lib.card(state.card).unwrap().unwrap().back, "my own words");
}

#[test]
fn a_deleted_card_is_never_written() {
    let (mut lib, _) = device_at(T0);
    let mut c = from_file("hola", "g1", 1);
    first(&mut lib, vec![c.clone()]);
    let id = only_card(&lib);
    lib.delete(EntityRef::Card(id)).unwrap();
    c.source.as_mut().unwrap().version = 2;
    c.new.front = "changed".into();
    c.reviews = vec![answer(T0 + 60_000)];
    let report = again(&mut lib, vec![c], T0 + HOUR_MS);
    assert_eq!((report.added, report.updated, report.reviews), (0, 0, 0));
    let state = source(&lib, "g1");
    assert!(state.deleted);
    assert_eq!(state.version, 1);
    assert!(lib.card(id).unwrap().is_none());
    assert_eq!(answer_times(&lib), Vec::<i64>::new());
}

#[test]
fn two_cards_from_one_source_match_the_lowest_id() {
    let (mut lib, _) = device_at(T0);
    first(&mut lib, vec![from_file("a", "g1", 1), from_file("b", "g1", 1)]);
    let ids: Vec<CardId> = {
        let deck = lib.card(only_card(&lib)).unwrap().unwrap().deck;
        let mut ids: Vec<_> = lib.cards_page(deck, None, 10).unwrap().into_iter().map(|r| r.id).collect();
        ids.sort_unstable_by_key(CardId::as_uuid);
        ids
    };
    assert_eq!(ids.len(), 2);
    assert_eq!(source(&lib, "g1").card, ids[0]);
}

#[test]
fn added_uses_the_imported_time() {
    let (mut lib, _) = device_at(T0);
    let mut c = from_file("hola", "g1", 1);
    c.added = Some(T0 - 400 * DAY_MS);
    first(&mut lib, vec![c, from_file("adiós", "g2", 1)]);
    let mut added: Vec<i64> = column(&lib, "cards", "added")
        .into_iter()
        .map(|c| match c {
            Cell::Integer(t) => t,
            other => panic!("added is {other:?}"),
        })
        .collect();
    added.sort_unstable();
    assert_eq!(added, [T0 - 400 * DAY_MS, T0], "the file's time, else now");
}

#[test]
fn added_is_never_reset_by_importing_again() {
    let (mut lib, _) = device_at(T0);
    let mut c = from_file("hola", "g1", 1);
    c.added = Some(T0 - 400 * DAY_MS);
    first(&mut lib, vec![c.clone()]);
    c.added = Some(T0 - 10 * DAY_MS);
    c.source.as_mut().unwrap().version = 2;
    again(&mut lib, vec![c], T0 + HOUR_MS);
    assert_eq!(column(&lib, "cards", "added"), [Cell::Integer(T0 - 400 * DAY_MS)]);
    lib.rebuild_projection().unwrap();
    assert_eq!(
        column(&lib, "cards", "added"),
        [Cell::Integer(T0 - 400 * DAY_MS)],
        "as a rebuild works it out"
    );
}

#[test]
fn prompts_added_follows_added() {
    let (mut lib, _) = device_at(T0);
    let mut c = from_file("{{c1::uno}} {{c2::dos}}", "g1", 1);
    c.new.kind = CardKind::Cloze;
    c.added = Some(T0 - 400 * DAY_MS);
    first(&mut lib, vec![c]);
    assert_eq!(column(&lib, "prompts", "added"), vec![Cell::Integer(T0 - 400 * DAY_MS); 2]);
}

#[test]
fn sub_decks_nest_and_a_taken_name_gets_a_number() {
    let (mut lib, _) = device_at(T0);
    lib.create_collection("Languages").unwrap();
    let mut a = from_file("hola", "g1", 1);
    a.deck = vec!["Spanish".into(), "Verbs".into()];
    let mut b = from_file("ser", "g2", 1);
    b.deck = vec!["Spanish".into(), "Verbs".into()];
    let c = from_file("adiós", "g3", 1);
    let report = first(&mut lib, vec![a, b, c]);
    let names: Vec<_> = lib.collections().unwrap().into_iter().map(|c| c.name).collect();
    assert!(names.contains(&"Languages 2".to_string()), "{names:?}");
    let decks = lib.decks(&Day::utc(T0)).unwrap();
    let spanish = decks.iter().find(|d| d.name == "Spanish").unwrap();
    let verbs = decks.iter().find(|d| d.name == "Verbs").unwrap();
    assert_eq!(decks.len(), 2, "one deck per path");
    assert_eq!(verbs.parent, Some(spanish.id));
    assert_eq!(spanish.collection, report.collection);
}

#[test]
fn a_matched_card_says_where_it_sits() {
    let (mut lib, _) = device_at(T0);
    let mut a = from_file("hola", "g1", 1);
    a.deck = vec!["Spanish".into(), "Verbs".into()];
    let b = from_file("ser", "g2", 1);
    first(&mut lib, vec![a, b]);
    assert_eq!(*source(&lib, "g1").path, ["Spanish".to_string(), "Verbs".into()]);
    assert_eq!(*source(&lib, "g2").path, ["Spanish".to_string()]);
    lib.set_deck(deck_named(&lib, "Spanish"), vec![DeckField::Name("Español".into())]).unwrap();
    assert_eq!(*source(&lib, "g1").path, ["Español".to_string(), "Verbs".into()]);
}

#[test]
fn a_batch_of_cards_already_here_makes_no_collection() {
    let (mut lib, _) = device_at(T0);
    first(&mut lib, vec![from_file("hola", "g1", 1)]);
    let before = lib.collections().unwrap().len();
    let mut newer = from_file("buenos días", "g1", 2);
    newer.matched = Some(source(&lib, "g1").card);
    let batch =
        |cards| ImportBatch { collection: ImportCollection::Nowhere, cards, started_ms: T0 + HOUR_MS };
    let report = lib.import_batch(&batch(vec![newer])).unwrap();
    assert_eq!((report.collection, report.updated), (None, 1));
    assert_eq!(lib.collections().unwrap().len(), before);
}

#[test]
fn new_cards_can_go_to_decks_in_no_collection() {
    let (mut lib, _) = device_at(T0);
    let batch = |cards| ImportBatch { collection: ImportCollection::Nowhere, cards, started_ms: T0 };
    let report = lib.import_batch(&batch(vec![from_file("hola", "g1", 1)])).unwrap();
    assert_eq!((report.collection, report.added), (None, 1));
    let spanish = deck_named(&lib, "Spanish");
    assert_eq!(source(&lib, "g1").collection, None);
    // The next batch joins the same deck, as its plan found, and one in a collection isn't it.
    let uni = lib.create_collection("Uni").unwrap();
    let other = lib.create_deck("Spanish", Some(uni)).unwrap();
    let there = |word: &str, guid: &str| ImportCard { here: vec![spanish], ..from_file(word, guid, 1) };
    lib.import_batch(&batch(vec![there("ser", "g2")])).unwrap();
    assert_eq!(lib.decks(&Day::utc(T0)).unwrap().len(), 2);
    assert_eq!(lib.deck_counts(&[spanish]).unwrap().cards, 2);
    // A deck whose collection was deleted is in none, and comes back from Archived.
    lib.move_deck(spanish, None, Some(uni)).unwrap();
    lib.delete_tree(other).unwrap();
    lib.delete(EntityRef::Collection(uni)).unwrap();
    lib.set_archived(EntityRef::Deck(spanish), true).unwrap();
    let more = vec![there("tener", "g3")];
    let back = lib.import_puts_back(&ImportCollection::Nowhere, &more).unwrap();
    assert_eq!(back, [PutBack { what: EntityRef::Deck(spanish), name: "Spanish".into() }]);
    lib.import_batch(&batch(more)).unwrap();
    assert_eq!(lib.deck_counts(&[spanish]).unwrap().cards, 3);
    assert_eq!(lib.archived().unwrap(), []);
}

#[test]
fn an_empty_deck_in_no_collection_takes_new_cards_of_its_name() {
    let (mut lib, _) = device_at(T0);
    // One whose collection was deleted is in none.
    let uni = lib.create_collection("Uni").unwrap();
    let empty = lib.create_deck("Spanish", Some(uni)).unwrap();
    lib.delete(EntityRef::Collection(uni)).unwrap();
    lib.import_batch(&new_in(&["Spanish"], &[], "g1")).unwrap();
    assert_eq!(held(&lib), [("Spanish".to_owned(), 1)]);
    assert_eq!(lib.deck_counts(&[empty]).unwrap().cards, 1);
}

#[test]
fn a_card_brought_back_is_the_one_matched() {
    let (mut lib, _) = device_at(T0);
    first(&mut lib, vec![from_file("hola", "g1", 1)]);
    lib.delete_cards(&[source(&lib, "g1").card]).unwrap();
    let deleted = source(&lib, "g1");
    assert!(deleted.deleted);
    first(&mut lib, vec![from_file("hola", "g1", 1)]);
    let back = source(&lib, "g1");
    assert!(!back.deleted && back.card != deleted.card, "the live card, though its id is higher");
}

#[test]
fn a_source_id_over_200_bytes_is_refused() {
    let (mut lib, _) = device_at(T0);
    let c = from_file("hola", &"x".repeat(200), 1);
    let batch = ImportBatch { collection: ImportCollection::New("L".into()), cards: vec![c], started_ms: T0 };
    assert!(lib.import_batch(&batch).is_err());
}

#[test]
fn a_half_written_batch_leaves_nothing() {
    let (mut lib, _) = device_at(T0);
    let mut good = from_file("hola", "g1", 1);
    good.reviews = vec![answer(T0 - DAY_MS)];
    let mut bad = from_file("adiós", "g2", 1);
    bad.deck = vec!["Other".into()];
    // A card matched to one that doesn't exist: found only when it is written.
    bad.matched = Some(CardId::new());
    let batch =
        ImportBatch { collection: ImportCollection::New("L".into()), cards: vec![good, bad], started_ms: T0 };
    assert!(lib.import_batch(&batch).is_err());
    assert_eq!(lib.collections().unwrap().len(), 0);
    assert_eq!(lib.decks(&Day::utc(T0)).unwrap().len(), 0);
    assert_eq!(answer_times(&lib), Vec::<i64>::new());
    assert_eq!(lib.sources("anki:").unwrap().len(), 0);
}

#[test]
fn an_imported_batch_syncs() {
    let (mut a, _) = device_at(T0);
    let mut c = from_file("hola", "g1", 1);
    c.added = Some(T0 - 400 * DAY_MS);
    c.reviews = vec![answer(T0 - DAY_MS), answer(T0 + DAY_MS)];
    first(&mut a, vec![c]);
    let (mut b, _) = device_at(T0);
    send(&a, &mut b);
    assert_eq!(a.snapshot().unwrap(), b.snapshot().unwrap());
    assert_eq!(source(&b, "g1").answers_to, T0 + DAY_MS);
}

#[test]
fn the_answer_mark_never_falls() {
    // Device b takes answers to day 3; device a, later by its clock but not
    // yet synced, takes an older copy of the file with answers to day 2.
    let (mut a, clock_a) = device_at(T0);
    let mut c = from_file("hola", "g1", 1);
    c.reviews = vec![answer(T0 - 10 * DAY_MS)];
    first(&mut a, vec![c.clone()]);
    let (mut b, _) = device_at(T0 + HOUR_MS);
    send(&a, &mut b);
    let mut newer = c.clone();
    newer.reviews.push(answer(T0 - 3 * DAY_MS));
    again(&mut b, vec![newer.clone()], T0 + HOUR_MS);
    clock_a.advance(2 * HOUR_MS);
    let mut older = c;
    older.reviews.push(answer(T0 - 5 * DAY_MS));
    again(&mut a, vec![older], T0 + 2 * HOUR_MS);
    common::exchange(&mut a, &mut b);
    assert_eq!(source(&a, "g1").answers_to, T0 - 3 * DAY_MS);
    assert_eq!(source(&b, "g1").answers_to, T0 - 3 * DAY_MS);
    assert_eq!(again(&mut b, vec![newer.clone()], T0 + 3 * HOUR_MS).reviews, 0, "nothing comes in twice");
    assert_eq!(again(&mut a, vec![newer], T0 + 3 * HOUR_MS).reviews, 0, "nothing comes in twice");
}

#[test]
fn a_card_from_text_has_no_source() {
    let (mut lib, _) = device_at(T0);
    let mut c = from_file("hola", "g1", 1);
    c.source = None;
    let report = first(&mut lib, vec![c]);
    assert_eq!(report.added, 1);
    assert_eq!(lib.sources("").unwrap().len(), 0, "nothing to match it by");
}

#[test]
fn an_edit_made_after_planning_is_kept_under_update() {
    let (mut lib, clock) = device_at(T0);
    let mut c = from_file("hola", "g1", 1);
    first(&mut lib, vec![c.clone()]);
    // Planned while the card was unedited: Update takes the file's newer fields.
    c.new.back = "the file's newer back".into();
    c.source.as_mut().unwrap().version = 2;
    c.keep_edits = true;
    // The person edits the card before its batch is written.
    clock.advance(HOUR_MS);
    lib.edit_card(only_card(&lib), vec![CardField::Back("my own words".into())]).unwrap();
    let report = again(&mut lib, vec![c.clone()], T0 + 2 * HOUR_MS);
    assert_eq!(report.updated, 0);
    let state = source(&lib, "g1");
    assert_eq!((state.version, state.edited_since), (1, true), "the card still holds its edit");
    assert_eq!(lib.card(state.card).unwrap().unwrap().back, "my own words");

    // Replace keeps no edit.
    c.keep_edits = false;
    let report = again(&mut lib, vec![c], T0 + 3 * HOUR_MS);
    assert_eq!(report.updated, 1);
    assert_eq!(lib.card(state.card).unwrap().unwrap().back, "the file's newer back");
}

#[test]
fn a_deck_path_deeper_than_the_limit_is_refused() {
    let (mut lib, _) = device_at(T0);
    let mut c = from_file("hola", "g1", 1);
    c.deck = (0..=kata_core::MAX_DECK_LEVELS).map(|i| format!("l{i}")).collect();
    let batch = ImportBatch { collection: ImportCollection::New("L".into()), cards: vec![c], started_ms: T0 };
    let err = lib.import_batch(&batch).unwrap_err();
    assert!(matches!(err, kata_core::CoreError::InvalidInput(_)), "{err:?}");
}

/// The archived collection and decks, by name.
fn archived_names(lib: &Library) -> Vec<String> {
    lib.archived().unwrap().into_iter().map(|a| a.name).collect()
}

/// The file again, with a new card (`g2`) in `path` beside the first.
fn again_with_new(lib: &Library, path: &[&str]) -> (ImportCollection, Vec<ImportCard>) {
    let mut kept = from_file("hola", "g1", 1);
    let mut new = from_file("adios", "g2", 1);
    new.deck = path.iter().map(|&p| p.to_owned()).collect();
    let state = source(lib, "g1");
    kept.matched = Some(state.card);
    kept.take_fields = false;
    (ImportCollection::Existing(state.collection.unwrap()), vec![kept, new])
}

#[test]
fn importing_again_puts_an_archived_collection_back() {
    let (mut lib, _) = device_at(T0);
    let report = first(&mut lib, vec![from_file("hola", "g1", 1)]);
    lib.set_archived(EntityRef::Collection(report.collection.unwrap()), true).unwrap();
    let (collection, cards) = again_with_new(&lib, &["Spanish"]);
    let back = lib.import_puts_back(&collection, &cards).unwrap();
    assert_eq!(
        back,
        [PutBack { what: EntityRef::Collection(report.collection.unwrap()), name: "Languages".into() }]
    );
    lib.import_batch(&ImportBatch { collection, cards, started_ms: T0 }).unwrap();
    assert_eq!(archived_names(&lib), Vec::<String>::new());
    assert_eq!(lib.collections().unwrap().iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Languages"]);
}

#[test]
fn importing_again_puts_archived_decks_on_the_way_back() {
    let (mut lib, _) = device_at(T0);
    let mut c = from_file("hola", "g1", 1);
    c.deck = vec!["Spanish".into(), "Verbs".into()];
    first(&mut lib, vec![c]);
    let day = Day::utc(T0);
    let all = lib.decks(&day).unwrap();
    let id = |name: &str| all.iter().find(|d| d.name == name).unwrap().id;
    let (spanish, verbs) = (id("Spanish"), id("Verbs"));
    lib.set_archived(EntityRef::Deck(spanish), true).unwrap();
    lib.set_archived(EntityRef::Deck(verbs), true).unwrap();
    let (collection, cards) = again_with_new(&lib, &["Spanish", "Verbs"]);
    let back: Vec<String> =
        lib.import_puts_back(&collection, &cards).unwrap().into_iter().map(|b| b.name).collect();
    assert_eq!(back, ["Spanish", "Verbs"]);
    let report = lib.import_batch(&ImportBatch { collection, cards, started_ms: T0 }).unwrap();
    assert_eq!(report.added, 1);
    assert_eq!(archived_names(&lib), Vec::<String>::new());
}

#[test]
fn a_matched_card_with_nothing_new_leaves_its_archived_deck_alone() {
    let (mut lib, _) = device_at(T0);
    first(&mut lib, vec![from_file("hola", "g1", 1)]);
    let spanish = lib.decks(&Day::utc(T0)).unwrap()[0].id;
    lib.set_archived(EntityRef::Deck(spanish), true).unwrap();
    let (collection, mut cards) = again_with_new(&lib, &["Spanish"]);
    cards.pop();
    assert_eq!(lib.import_puts_back(&collection, &cards).unwrap(), []);
    lib.import_batch(&ImportBatch { collection, cards, started_ms: T0 }).unwrap();
    assert_eq!(archived_names(&lib), ["Spanish"]);
}

#[test]
fn a_collection_archived_and_then_deleted_stays_deleted() {
    let (mut lib, _) = device_at(T0);
    let uni = first(&mut lib, vec![from_file("hola", "g1", 1)]).collection.unwrap();
    lib.set_archived(EntityRef::Collection(uni), true).unwrap();
    lib.delete(EntityRef::Collection(uni)).unwrap();
    let mut changed = from_file("buenas", "g1", 2);
    changed.matched = Some(source(&lib, "g1").card);
    let (collection, cards) = (ImportCollection::Nowhere, vec![changed]);
    assert_eq!(lib.import_puts_back(&collection, &cards).unwrap(), []);
    lib.import_batch(&ImportBatch { collection, cards, started_ms: T0 }).unwrap();
    assert!(!lib.is_live(EntityRef::Collection(uni)).unwrap());
}

/// A deck deleted while archived is back, still archived, once a card of it is.
#[test]
fn an_archived_deck_kept_by_one_card_comes_back_from_archived() {
    let (mut lib, _) = device_at(T0);
    let batch = |cards| ImportBatch { collection: ImportCollection::Nowhere, cards, started_ms: T0 };
    lib.import_batch(&batch(vec![from_file("hola", "g1", 1), from_file("ser", "g2", 1)])).unwrap();
    let spanish = deck_named(&lib, "Spanish");
    let kept = source(&lib, "g1").card;
    lib.delete_cards(&[kept]).unwrap();
    lib.set_archived(EntityRef::Deck(spanish), true).unwrap();
    lib.delete_tree(spanish).unwrap();
    lib.restore_deleted(EntityRef::Card(kept)).unwrap();
    assert_eq!(archived_names(&lib), ["Spanish"]);
    let more = vec![ImportCard { here: vec![spanish], ..from_file("tener", "g3", 1) }];
    let back = lib.import_puts_back(&ImportCollection::Nowhere, &more).unwrap();
    assert_eq!(back, [PutBack { what: EntityRef::Deck(spanish), name: "Spanish".into() }]);
    lib.import_batch(&batch(more)).unwrap();
    assert_eq!(archived_names(&lib), Vec::<String>::new());
}

#[test]
fn a_file_with_nothing_new_leaves_its_archived_collection_alone() {
    let (mut lib, _) = device_at(T0);
    let report = first(&mut lib, vec![from_file("hola", "g1", 1)]);
    lib.set_archived(EntityRef::Collection(report.collection.unwrap()), true).unwrap();
    let (collection, mut cards) = again_with_new(&lib, &["Spanish"]);
    cards.pop();
    assert_eq!(lib.import_puts_back(&collection, &cards).unwrap(), []);
    lib.import_batch(&ImportBatch { collection, cards, started_ms: T0 }).unwrap();
    assert_eq!(archived_names(&lib), ["Languages"]);
}

/// A deck by name, archived or not.
fn deck_named(lib: &Library, name: &str) -> kata_core::ids::DeckId {
    let day = Day::utc(T0);
    let mut all = lib.decks(&day).unwrap();
    all.extend(lib.hidden_decks(&day).unwrap());
    all.into_iter().find(|d| d.name == name).unwrap().id
}

#[test]
fn a_changed_card_in_another_collection_restores_that_collection_only() {
    let (mut lib, _) = device_at(T0);
    let mut french = from_file("bonjour", "g2", 1);
    french.deck = vec!["French".into()];
    let report = first(&mut lib, vec![from_file("hola", "g1", 1), french]);
    let other = lib.create_collection("Other").unwrap();
    lib.move_deck(deck_named(&lib, "French"), None, Some(other)).unwrap();
    lib.set_archived(EntityRef::Collection(report.collection.unwrap()), true).unwrap();
    lib.set_archived(EntityRef::Collection(other), true).unwrap();
    let mut kept = from_file("hola", "g1", 1);
    kept.matched = Some(source(&lib, "g1").card);
    kept.take_fields = false;
    let mut changed = from_file("bonjour !", "g2", 2);
    changed.matched = Some(source(&lib, "g2").card);
    let cards = vec![kept, changed];
    let collection = ImportCollection::Existing(report.collection.unwrap());
    let back = lib.import_puts_back(&collection, &cards).unwrap();
    assert_eq!(back, [PutBack { what: EntityRef::Collection(other), name: "Other".into() }]);
    lib.import_batch(&ImportBatch { collection, cards, started_ms: T0 }).unwrap();
    assert_eq!(archived_names(&lib), ["Languages"]);
}

#[test]
fn a_changed_card_restores_its_archived_deck_whatever_collection_the_file_goes_to() {
    let (mut lib, _) = device_at(T0);
    first(&mut lib, vec![from_file("hola", "g1", 1)]);
    let spanish = deck_named(&lib, "Spanish");
    lib.move_deck(spanish, None, None).unwrap();
    lib.set_archived(EntityRef::Deck(spanish), true).unwrap();
    let mut changed = from_file("hola !", "g1", 2);
    changed.matched = Some(source(&lib, "g1").card);
    let cards = vec![changed];
    // No matched card has a collection, so the plan makes a new one.
    let collection = ImportCollection::New("Languages".into());
    let back: Vec<String> =
        lib.import_puts_back(&collection, &cards).unwrap().into_iter().map(|b| b.name).collect();
    assert_eq!(back, ["Spanish"]);
    lib.import_batch(&ImportBatch { collection, cards, started_ms: T0 }).unwrap();
    assert_eq!(archived_names(&lib), Vec::<String>::new());
}

#[test]
fn only_the_archived_decks_a_card_goes_through_are_restored() {
    let (mut lib, _) = device_at(T0);
    let mut verbs = from_file("hablar", "g1", 1);
    verbs.deck = vec!["Spanish".into(), "Verbs".into()];
    let mut nouns = from_file("casa", "g2", 1);
    nouns.deck = vec!["Spanish".into(), "Nouns".into()];
    first(&mut lib, vec![verbs, nouns]);
    lib.set_archived(EntityRef::Deck(deck_named(&lib, "Verbs")), true).unwrap();
    lib.set_archived(EntityRef::Deck(deck_named(&lib, "Nouns")), true).unwrap();
    let state = source(&lib, "g1");
    let mut new = from_file("comer", "g3", 1);
    new.deck = vec!["Spanish".into(), "Verbs".into()];
    let cards = vec![new];
    let collection = ImportCollection::Existing(state.collection.unwrap());
    let back: Vec<String> =
        lib.import_puts_back(&collection, &cards).unwrap().into_iter().map(|b| b.name).collect();
    assert_eq!(back, ["Verbs"]);
    lib.import_batch(&ImportBatch { collection, cards, started_ms: T0 }).unwrap();
    assert_eq!(archived_names(&lib), ["Nouns"]);
}

#[test]
fn a_card_keeping_its_edit_leaves_its_archived_deck_alone() {
    let (mut lib, clock) = device_at(T0);
    first(&mut lib, vec![from_file("hola", "g1", 1)]);
    clock.advance(HOUR_MS);
    lib.edit_card(only_card(&lib), vec![CardField::Back("my own words".into())]).unwrap();
    let spanish = deck_named(&lib, "Spanish");
    lib.set_archived(EntityRef::Deck(spanish), true).unwrap();
    // Update: the file's newer fields don't replace an edit made here.
    let mut changed = from_file("hola !", "g1", 2);
    changed.matched = Some(source(&lib, "g1").card);
    changed.keep_edits = true;
    let collection = ImportCollection::Existing(source(&lib, "g1").collection.unwrap());
    let cards = vec![changed];
    assert_eq!(lib.import_puts_back(&collection, &cards).unwrap(), []);
    let report = lib.import_batch(&ImportBatch { collection, cards, started_ms: T0 + 2 * HOUR_MS }).unwrap();
    assert_eq!(report.updated, 0);
    assert_eq!(archived_names(&lib), ["Spanish"]);
}

#[test]
fn a_question_the_card_gains_brings_answers_from_before_its_mark() {
    let boxed = |n: u16| format!("{{{{c{n}::image-occlusion:rect:left=.{n}:top=.1:width=.1:height=.1}}}}");
    let picture = |numbers: &[u16], answers: &[(u16, i64)], version| {
        let front: Vec<String> = numbers.iter().map(|n| boxed(*n)).collect();
        let reviews =
            answers.iter().map(|&(n, at)| ImportReview { key: PromptKey::cloze(n).unwrap(), ..answer(at) });
        let mut c = from_file(&front.join("\n"), "g1", version);
        (c.new.kind, c.reviews) = (CardKind::Picture, reviews.collect());
        c
    };
    let (mut lib, _) = device_at(T0);
    first(&mut lib, vec![picture(&[1], &[(1, T0 - DAY_MS)], 1)]);
    assert_eq!(source(&lib, "g1").asks, [PromptKey::cloze(1).unwrap()]);
    // Answered before the mark: the one it holds isn't given twice.
    let more = picture(&[1, 2], &[(1, T0 - DAY_MS), (2, T0 - 3 * DAY_MS), (2, T0 - 2 * DAY_MS)], 2);
    assert_eq!(again(&mut lib, vec![more.clone()], T0).reviews, 2);
    assert_eq!(answer_times(&lib), [T0 - 3 * DAY_MS, T0 - 2 * DAY_MS, T0 - DAY_MS]);
    assert_eq!(source(&lib, "g1").answers_to, T0 - DAY_MS, "the mark stays the later");
    assert_eq!(again(&mut lib, vec![more], T0).reviews, 0);
}

/// One new card in the deck at `path`, the first of its decks those in `here`.
fn new_in(path: &[&str], here: &[DeckId], guid: &str) -> ImportBatch {
    let mut card = from_file(guid, guid, 1);
    card.deck = path.iter().map(|name| (*name).to_owned()).collect();
    card.here = here.to_vec();
    ImportBatch { collection: ImportCollection::Nowhere, cards: vec![card], started_ms: T0 }
}

/// Every deck's name and the cards it holds itself, by name.
fn held(lib: &Library) -> Vec<(String, u32)> {
    let mut held: Vec<(String, u32)> =
        lib.decks(&Day::utc(T0)).unwrap().into_iter().map(|d| (d.name, d.total)).collect();
    held.sort_unstable();
    held
}

#[test]
fn a_deck_moved_out_during_an_import_keeps_its_deleted_parent_deleted() {
    let (mut lib, _) = device_at(T0);
    let mut decks = FileDecks::default();
    lib.import_next(&new_in(&["Spanish", "Verbs"], &[], "g1"), &mut decks).unwrap();
    let (spanish, verbs) = (deck_named(&lib, "Spanish"), deck_named(&lib, "Verbs"));
    let uni = lib.create_collection("Uni").unwrap();
    lib.move_deck(verbs, None, Some(uni)).unwrap();
    lib.delete_tree(spanish).unwrap();
    lib.set_archived(EntityRef::Collection(uni), true).unwrap();
    // It is where the cards go, so it comes back, and Spanish isn't made again.
    lib.import_next(&new_in(&["Spanish", "Verbs"], &[], "g2"), &mut decks).unwrap();
    assert_eq!(lib.archived().unwrap(), []);
    assert_eq!(held(&lib), [("Verbs".to_owned(), 2)]);
}

#[test]
fn a_planned_deck_moved_out_and_archived_comes_back_alone() {
    let (mut lib, _) = device_at(T0);
    lib.import_batch(&new_in(&["Spanish", "Verbs"], &[], "g1")).unwrap();
    let planned = [deck_named(&lib, "Spanish"), deck_named(&lib, "Verbs")];
    let uni = lib.create_collection("Uni").unwrap();
    lib.move_deck(planned[1], None, Some(uni)).unwrap();
    lib.delete_tree(planned[0]).unwrap();
    lib.set_archived(EntityRef::Collection(uni), true).unwrap();
    let batch = new_in(&["Spanish", "Verbs"], &planned, "g2");
    let back = lib.import_puts_back(&batch.collection, &batch.cards).unwrap();
    assert_eq!(back, [PutBack { what: EntityRef::Collection(uni), name: "Uni".into() }]);
    lib.import_batch(&batch).unwrap();
    assert_eq!(lib.archived().unwrap(), []);
    assert_eq!(held(&lib), [("Verbs".to_owned(), 2)]);
}

#[test]
fn a_sub_deck_is_found_by_name_in_a_parent_moved_to_a_collection() {
    let (mut lib, _) = device_at(T0);
    lib.import_batch(&new_in(&["Spanish"], &[], "g1")).unwrap();
    let spanish = deck_named(&lib, "Spanish");
    let verbs = lib.create_deck("Verbs", None).unwrap();
    lib.move_deck(verbs, Some(spanish), None).unwrap();
    let uni = lib.create_collection("Uni").unwrap();
    lib.move_deck(spanish, None, Some(uni)).unwrap();
    lib.import_batch(&new_in(&["Spanish", "Verbs"], &[spanish], "g2")).unwrap();
    assert_eq!(held(&lib), [("Spanish".to_owned(), 1), ("Verbs".to_owned(), 1)]);
}

#[test]
fn a_planned_deck_deleted_since_never_gives_its_cards_to_another_of_its_name() {
    let (mut lib, _) = device_at(T0);
    let mine = lib.create_deck("Spanish", None).unwrap();
    let theirs = lib.create_deck("Spanish", None).unwrap();
    lib.delete_tree(theirs).unwrap();
    let mut decks = FileDecks::default();
    for guid in ["g1", "g2"] {
        lib.import_next(&new_in(&["Spanish"], &[theirs], guid), &mut decks).unwrap();
    }
    assert_eq!(held(&lib), [("Spanish".to_owned(), 0), ("Spanish".to_owned(), 2)]);
    assert_eq!(lib.deck_counts(&[mine]).unwrap().cards, 0);
}

#[test]
fn a_deck_deleted_during_an_import_stays_deleted_and_the_rest_go_to_a_new_one() {
    let (mut lib, _) = device_at(T0);
    let mut decks = FileDecks::default();
    lib.import_next(&new_in(&["Spanish"], &[], "g1"), &mut decks).unwrap();
    let first = deck_named(&lib, "Spanish");
    lib.delete_tree(first).unwrap();
    lib.import_next(&new_in(&["Spanish"], &[], "g2"), &mut decks).unwrap();
    assert_eq!(held(&lib), [("Spanish".to_owned(), 1)]);
    assert_ne!(deck_named(&lib, "Spanish"), first);
}

#[test]
fn a_deck_deleted_during_an_import_never_gives_the_rest_to_another_that_took_its_name() {
    let (mut lib, _) = device_at(T0);
    let uni = lib.create_collection("Uni").unwrap();
    let theirs = lib.create_deck("Spanish", Some(uni)).unwrap();
    lib.add_card(theirs, card(CardKind::Basic, "Theirs")).unwrap();
    let mut decks = FileDecks::default();
    let report = lib.import_next(&new_in(&["Spanish"], &[], "g1"), &mut decks).unwrap();
    assert_eq!(report.added, 1);
    let mine = lib.decks(&Day::utc(T0)).unwrap().into_iter().find(|d| d.id != theirs).unwrap().id;
    lib.delete_tree(mine).unwrap();
    lib.move_deck(theirs, None, None).unwrap();
    for guid in ["g2", "g3"] {
        lib.import_next(&new_in(&["Spanish"], &[], guid), &mut decks).unwrap();
    }
    assert_eq!(held(&lib), [("Spanish".to_owned(), 1), ("Spanish".to_owned(), 2)]);
    assert_eq!(lib.deck_counts(&[theirs]).unwrap().cards, 1);
}

#[test]
fn a_deck_first_reached_later_in_an_import_never_joins_one_that_came_meanwhile_with_cards() {
    let (mut lib, _) = device_at(T0);
    let mut decks = FileDecks::default();
    lib.import_next(&new_in(&["French"], &[], "g1"), &mut decks).unwrap();
    let theirs = lib.create_deck("Spanish", None).unwrap();
    lib.add_card(theirs, card(CardKind::Basic, "Theirs")).unwrap();
    for guid in ["g2", "g3"] {
        lib.import_next(&new_in(&["Spanish"], &[], guid), &mut decks).unwrap();
    }
    assert_eq!(held(&lib), [("French".to_owned(), 1), ("Spanish".to_owned(), 1), ("Spanish".to_owned(), 2)]);
    assert_eq!(lib.deck_counts(&[theirs]).unwrap().cards, 1);
}

#[test]
fn a_deck_deleted_and_restored_during_an_import_takes_the_rest_of_its_cards() {
    let (mut lib, _) = device_at(T0);
    let mut decks = FileDecks::default();
    lib.import_next(&new_in(&["Spanish"], &[], "g1"), &mut decks).unwrap();
    let spanish = deck_named(&lib, "Spanish");
    lib.delete_tree(spanish).unwrap();
    lib.import_next(&new_in(&["French"], &[], "g2"), &mut decks).unwrap();
    lib.restore_deleted(EntityRef::Deck(spanish)).unwrap();
    lib.import_next(&new_in(&["Spanish"], &[], "g3"), &mut decks).unwrap();
    assert_eq!(held(&lib), [("French".to_owned(), 1), ("Spanish".to_owned(), 2)]);
}

#[test]
fn a_planned_deck_in_the_archive_comes_back_though_the_import_makes_a_collection() {
    let (mut lib, _) = device_at(T0);
    lib.import_batch(&new_in(&["Spanish"], &[], "g1")).unwrap();
    let spanish = deck_named(&lib, "Spanish");
    lib.set_archived(EntityRef::Deck(spanish), true).unwrap();
    let batch = ImportBatch {
        collection: ImportCollection::New("Languages".into()),
        ..new_in(&["Spanish"], &[spanish], "g2")
    };
    lib.import_batch(&batch).unwrap();
    assert_eq!(lib.archived().unwrap(), []);
    assert_eq!(held(&lib), [("Spanish".to_owned(), 2)]);
}
