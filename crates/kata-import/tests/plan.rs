// SPDX-License-Identifier: AGPL-3.0-or-later
//! The import plan: where each card goes, what its fields become, which
//! answers come with it, and what importing a file again does.

mod common;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use common::{
    Entry, LEGACY_SCHEMA, basic_package, fixture, legacy_with, proto_media_list, read, read_bytes,
    with_media_list,
};
use kata_core::clock::ManualClock;
use kata_core::day::Day;
use kata_core::event::{CardField, EntityRef};
use kata_core::ids::{CardId, CollectionId};
use kata_core::model::CardKind;
use kata_core::store::{ImportBatch, ImportCollection, Library, SourceState};
use kata_import::plan::{self, Again, ImportPlan, Side, SkipWhy, TypeKind};
use kata_import::{Limits, Package, notes, text};

/// 1 March 2027, after every answer in the fixtures.
const NOW: i64 = 1_803_945_600_000;

fn library() -> Library {
    Library::open_in_memory(Box::new(ManualClock::new(NOW))).unwrap()
}

/// Writes the plan's cards, as Task 6 will in batches, leaving out media.
fn import(lib: &mut Library, plan: &ImportPlan) {
    let cards = plan.cards.iter().map(|c| c.card.clone()).collect();
    lib.import_batch(&ImportBatch { collection: plan.collection.clone(), cards, started_ms: NOW }).unwrap();
}

fn known(lib: &Library) -> HashMap<String, SourceState> {
    lib.sources(plan::source_prefix(kata_import::SourceKind::Anki)).unwrap()
}

/// The library's card made from the note with this guid.
fn card_from(lib: &Library, guid: &str) -> CardId {
    known(lib)[&format!("anki:{guid}")].card
}

fn skipped(plan: &ImportPlan, why: SkipWhy) -> u32 {
    plan.skipped.iter().find(|(w, _)| *w == why).map_or(0, |(_, n)| *n)
}

fn live_cards(lib: &Library) -> usize {
    known(lib).values().filter(|s| !s.deleted).count()
}

/// The guids of the notes `sample-updated.apkg` changed.
fn changed_guids(old: &Package, new: &Package) -> Vec<String> {
    let before: HashMap<&str, i64> = old.notes.iter().map(|n| (n.guid.as_str(), n.modified_s)).collect();
    new.notes
        .iter()
        .filter(|n| before.get(n.guid.as_str()).is_some_and(|m| n.modified_s > *m))
        .map(|n| n.guid.clone())
        .collect()
}

#[test]
fn the_modern_fixture_plans() {
    let package = read("sample-modern.apkg");
    let plan = plan::build(&package, &HashMap::new(), Again::Update, NOW);
    assert_eq!(plan.collection, ImportCollection::New("sample-modern".into()));
    // The image occlusion note is skipped and listed; the other 280 come in.
    assert_eq!(skipped(&plan, SkipWhy::ImageOcclusion), 1);
    assert_eq!(plan.cards.len(), 280);
    // A deck for each source deck holding a kept card, named by its path.
    let io = package.types.iter().find(|(_, t)| t.name == "Image Occlusion").map(|(id, _)| *id).unwrap();
    let mut want = BTreeSet::new();
    for note in package.notes.iter().filter(|n| n.mid != io) {
        let first = package.cards.iter().filter(|c| c.note == note.id).min_by_key(|c| c.ord).unwrap();
        want.insert(package.decks[&first.deck].join(" › "));
    }
    let got: BTreeSet<String> = plan.decks.iter().map(|d| d.name.clone()).collect();
    assert_eq!(got, want);
    assert!(got.contains("Programming › Python"), "{got:?}");
    assert_eq!(plan.decks.iter().map(|d| d.cards).sum::<u32>(), 280);
    // The custom type is listed with its unused field left out.
    let code = plan.types.iter().find(|t| t.name == "Code card").unwrap();
    assert!(!code.stock);
    assert_eq!(code.kind, TypeKind::Card(CardKind::Basic));
    assert!(code.fields.contains(&("Source".to_string(), Side::Out)), "{:?}", code.fields);
    let cloze = plan.types.iter().find(|t| t.name == "Cloze").unwrap();
    assert!(cloze.stock);
    assert_eq!(cloze.fields, [("Text".to_string(), Side::Front), ("Back Extra".to_string(), Side::Extra)]);
    // Every graded answer on a kept card is planned.
    let kept: HashSet<i64> = package.notes.iter().filter(|n| n.mid != io).map(|n| n.id).collect();
    let on_kept: HashSet<i64> =
        package.cards.iter().filter(|c| kept.contains(&c.note)).map(|c| c.id).collect();
    let answers = package.reviews.iter().filter(|r| on_kept.contains(&r.card)).count();
    assert_eq!(plan.progress.answers as usize, answers);
    assert_eq!(plan.cards.iter().map(|c| c.card.reviews.len()).sum::<usize>(), answers);
    assert!(plan.again.is_none());
    // A card is suspended when every one of its source cards is, and listed when some are.
    let mut all = 0;
    let mut some = 0;
    for note in package.notes.iter().filter(|n| n.mid != io) {
        let cards: Vec<_> = package.cards.iter().filter(|c| c.note == note.id).collect();
        let n = cards.iter().filter(|c| c.suspended).count();
        if n == cards.len() {
            all += 1;
        } else if n > 0 {
            some += 1;
        }
    }
    assert!(all > 0, "the fixture suspends some cards");
    assert_eq!((plan.progress.suspended, plan.progress.partly_suspended), (all, some));
    assert_eq!(plan.cards.iter().filter(|c| c.card.suspended).count(), all as usize);
    // Two fields on one side: the second under its name.
    let code_card = plan.cards.iter().find(|c| c.card.new.front.contains("**Code**")).map(|c| &c.card.new);
    assert!(code_card.is_some_and(|c| c.front.contains("```")), "{code_card:?}");
    // One image is kept (the other is on the skipped occlusion note); the
    // two sounds and a missing image are listed.
    assert_eq!((plan.media.images, plan.media.sounds), (1, 2));
    let not_kept = |why| {
        plan.media.not_kept.iter().filter(|(_, w)| *w == why).map(|(n, _)| n.as_str()).collect::<Vec<_>>()
    };
    assert_eq!(not_kept(plan::Why::Sound).len(), 2);
    assert_eq!(not_kept(plan::Why::Missing), ["missing-diagram.png"]);
    assert_eq!(plan.cards.iter().map(|c| c.images.len()).sum::<usize>(), 1);
    let entry = &package.media["paste-cell-wall.png"].entry;
    assert_eq!(plan.media.entries.iter().collect::<Vec<_>>(), [(&"paste-cell-wall.png".to_string(), entry)]);
    // Answered long before the import, many prompts are due.
    assert!(plan.decks.iter().map(|d| d.due).sum::<u32>() > 0);
    assert!(plan.progress.overdue > 0);
    // The source id is the note's guid.
    assert!(plan.cards.iter().all(|c| c.card.source.as_ref().is_some_and(|s| s.id.starts_with("anki:"))));
}

#[test]
fn only_graded_answers_are_planned() {
    let bytes = legacy_with(|c| {
        // A review log with no key, so a row can be written twice.
        let schema = LEGACY_SCHEMA
            .replace("CREATE TABLE revlog (id integer primary key,", "CREATE TABLE revlog (id integer,");
        c.execute_batch(&schema).unwrap();
        c.execute_batch(
            "INSERT INTO notes VALUES (1700000000000, 'g1', 7, 5, '', 'two plus two' || char(31) || 'four');
             INSERT INTO cards VALUES (200, 1700000000000, 1, 0, 2, 2);
             INSERT INTO revlog VALUES (1700000100000, 200, 3, 4000, 1);
             INSERT INTO revlog VALUES (1700000100000, 200, 3, 4000, 1);
             INSERT INTO revlog VALUES (1700000200000, 200, 0, 0, 4);
             INSERT INTO revlog VALUES (1700000300000, 200, 1, 2000, 1);",
        )
        .unwrap();
    });
    let package = read_bytes(&bytes, &Limits::DEFAULT).unwrap();
    let plan = plan::build(&package, &HashMap::new(), Again::Update, NOW);
    let times: Vec<i64> = plan.cards[0].card.reviews.iter().map(|r| r.at_ms).collect();
    assert_eq!(times, [1_700_000_100_000, 1_700_000_300_000], "the reschedule left out, the repeat once");
    assert_eq!(plan.progress.answers, 2);
    // A card that brings answers counts as added when its note was made.
    assert_eq!(plan.cards[0].card.added, Some(1_700_000_000_000));
}

/// A library holding `sample-modern.apkg`, and the updated file read.
fn imported_modern() -> (Library, Package, Package) {
    let mut lib = library();
    let modern = read("sample-modern.apkg");
    import(&mut lib, &plan::build(&modern, &HashMap::new(), Again::Update, NOW));
    (lib, modern, read("sample-updated.apkg"))
}

#[test]
fn importing_the_updated_file_under_update() {
    let (mut lib, modern, updated) = imported_modern();
    let changed = changed_guids(&modern, &updated);
    assert_eq!(changed.len(), 8);
    let edited = card_from(&lib, &changed[0]);
    lib.edit_card(edited, vec![CardField::Back("my own answer".into())]).unwrap();
    let untouched = card_from(&lib, &changed[1]);

    let plan = plan::build(&updated, &known(&lib), Again::Update, NOW);
    let again = plan.again.as_ref().expect("the file matches cards here");
    assert_eq!((again.changed, again.added), (8, 12));
    assert_eq!(again.new_answers, 0, "the matched cards took every answer the first time");
    assert_eq!(again.same, 280 - 8);
    assert_eq!(again.edited_in_kata, [edited]);
    assert_eq!(again.deleted_in_kata, 0);
    // The edited card isn't written; the other seven changed cards and the 12 new ones are.
    assert!(plan.cards.iter().all(|c| c.card.matched != Some(edited)));
    assert_eq!(plan.cards.iter().filter(|c| c.card.matched.is_some() && c.card.take_fields).count(), 7);
    assert_eq!(plan.cards.iter().filter(|c| c.card.matched.is_none()).count(), 12);
    let collection = known(&lib)[&format!("anki:{}", changed[0])].collection.unwrap();
    assert_eq!(plan.collection, ImportCollection::Existing(collection));

    let sides = |lib: &Library| {
        let c = lib.card(untouched).unwrap().unwrap();
        (c.front, c.back, c.extra)
    };
    let before = sides(&lib);
    import(&mut lib, &plan);
    assert_eq!(lib.card(edited).unwrap().unwrap().back, "my own answer");
    assert_ne!(sides(&lib), before, "the file's change came in");
    assert_eq!(live_cards(&lib), 292);
    assert_eq!(lib.collections().unwrap().len(), 1, "new cards join the same collection");
}

#[test]
fn under_replace_an_edited_card_takes_the_files_version_and_is_listed_first() {
    let (mut lib, modern, updated) = imported_modern();
    let changed = changed_guids(&modern, &updated);
    let edited = card_from(&lib, &changed[3]);
    lib.edit_card(edited, vec![CardField::Back("my own answer".into())]).unwrap();
    // A card edited here that the file didn't change is replaced too.
    let same_guid = &updated
        .notes
        .iter()
        .find(|n| !changed.contains(&n.guid) && n.mid == updated.notes[0].mid)
        .unwrap()
        .guid;
    let edited_same = card_from(&lib, same_guid);
    let file_back = lib.card(edited_same).unwrap().unwrap().back;
    lib.edit_card(edited_same, vec![CardField::Back("mine too".into())]).unwrap();

    let plan = plan::build(&updated, &known(&lib), Again::Replace, NOW);
    let again = plan.again.as_ref().unwrap();
    let listed: HashSet<CardId> = again.edited_in_kata.iter().copied().collect();
    assert_eq!(listed, HashSet::from([edited, edited_same]));
    import(&mut lib, &plan);
    assert_ne!(lib.card(edited).unwrap().unwrap().back, "my own answer");
    assert_eq!(lib.card(edited_same).unwrap().unwrap().back, file_back);
    assert!(!known(&lib).values().any(|s| s.edited_since), "every card now holds the file's version");
}

/// Every card's content, by source id.
fn contents(lib: &Library) -> BTreeMap<String, (CardKind, [String; 3], Vec<String>)> {
    let cards = known(lib).into_iter().filter(|(_, s)| !s.deleted);
    cards
        .map(|(id, s)| {
            let c = lib.card(s.card).unwrap().unwrap();
            (id, (c.kind, [c.front, c.back, c.extra], c.tags))
        })
        .collect()
}

#[test]
fn reading_every_card_again_mends_them_and_keeps_edits() {
    let (mut lib, modern, _) = imported_modern();
    let right = contents(&lib);
    // One card an older reader brought in wrongly, from the same version of
    // its note, and one edited here.
    let (wrong, edited) = (&modern.notes[0].guid, &modern.notes[1].guid);
    let (wrong, edited) = (card_from(&lib, wrong), card_from(&lib, edited));
    let mut badly = plan::build(&modern, &known(&lib), Again::ReadAgain, NOW);
    let card = badly.cards.iter_mut().find(|c| c.card.matched == Some(wrong)).unwrap();
    card.card.new.back = "run together".into();
    import(&mut lib, &badly);
    lib.edit_card(edited, vec![CardField::Back("my own answer".into())]).unwrap();
    assert!(plan::build(&modern, &known(&lib), Again::Update, NOW).cards.is_empty(), "nothing changed in it");

    let plan = plan::build(&modern, &known(&lib), Again::ReadAgain, NOW);
    let again = plan.again.as_ref().unwrap();
    assert_eq!((again.to_read, again.edited_in_kata.as_slice()), (279, [edited].as_slice()));
    assert!(plan.cards.iter().all(|c| c.card.matched != Some(edited) && c.card.reviews.is_empty()));
    import(&mut lib, &plan);
    let now = contents(&lib);
    let differ: Vec<_> = right.iter().filter(|(id, content)| now[*id] != **content).collect();
    assert_eq!(differ.len(), 1);
    assert_eq!(lib.card(edited).unwrap().unwrap().back, "my own answer");
}

#[test]
fn an_older_file_read_again_takes_nothing_back() {
    let mut lib = library();
    let (modern, updated) = (read("sample-modern.apkg"), read("sample-updated.apkg"));
    import(&mut lib, &plan::build(&updated, &HashMap::new(), Again::Update, NOW));
    let before = contents(&lib);
    let plan = plan::build(&modern, &known(&lib), Again::ReadAgain, NOW);
    assert_eq!(plan.again.as_ref().unwrap().to_read, 280 - 8);
    import(&mut lib, &plan);
    assert_eq!(contents(&lib), before);
}

#[test]
fn under_add_new_only_just_the_12_come_in() {
    let (mut lib, _, updated) = imported_modern();
    let plan = plan::build(&updated, &known(&lib), Again::AddNewOnly, NOW);
    assert_eq!(plan.cards.len(), 12);
    assert!(plan.cards.iter().all(|c| c.card.matched.is_none()));
    assert_eq!(plan.again.as_ref().unwrap().added, 12);
    import(&mut lib, &plan);
    assert_eq!(live_cards(&lib), 292);
    // Importing it again with Add new only changes nothing.
    let plan = plan::build(&updated, &known(&lib), Again::AddNewOnly, NOW);
    assert_eq!(plan.cards.len(), 0);
}

#[test]
fn no_card_is_ever_deleted() {
    let mut lib = library();
    let updated = read("sample-updated.apkg");
    import(&mut lib, &plan::build(&updated, &HashMap::new(), Again::Update, NOW));
    assert_eq!(live_cards(&lib), 292);
    // The older file lacks 12 of those notes; under every choice they stay.
    let modern = read("sample-modern.apkg");
    for again in [Again::Update, Again::Replace, Again::AddNewOnly] {
        let plan = plan::build(&modern, &known(&lib), again, NOW);
        import(&mut lib, &plan);
        assert_eq!(live_cards(&lib), 292);
    }
}

#[test]
fn a_first_import_has_no_again_choice() {
    let package = read("sample-modern.apkg");
    assert!(plan::build(&package, &HashMap::new(), Again::Update, NOW).again.is_none());
    // Cards from another file don't count.
    let (lib, _, _) = imported_modern();
    let other = read_bytes(&one_note_package("other-guid", 5, 7), &Limits::DEFAULT).unwrap();
    let plan = plan::build(&other, &known(&lib), Again::Update, NOW);
    assert!(plan.again.is_none());
    assert_eq!(plan.collection, ImportCollection::New("made-up".into()));
}

/// Two note types, Basic (7) and Basic and reversed (8), and one note `guid`
/// of type `mid` changed at `modified_s`, with its cards in deck 1, "Medicine".
fn one_note_package(guid: &str, modified_s: i64, mid: i64) -> Vec<u8> {
    let guid = guid.to_string();
    legacy_with(move |c| {
        c.execute_batch(LEGACY_SCHEMA).unwrap();
        c.execute_batch(
            "UPDATE col SET models = '{\"7\": {\"id\": 7, \"name\": \"Basic\", \"type\": 0, \"css\": \"\",
                 \"flds\": [{\"name\": \"Front\", \"ord\": 0}, {\"name\": \"Back\", \"ord\": 1}],
                 \"tmpls\": [{\"name\": \"Card 1\", \"ord\": 0, \"qfmt\": \"{{Front}}\", \"afmt\": \"{{Back}}\"}]},
               \"8\": {\"id\": 8, \"name\": \"Basic (and reversed card)\", \"type\": 0, \"css\": \"\",
                 \"flds\": [{\"name\": \"Front\", \"ord\": 0}, {\"name\": \"Back\", \"ord\": 1}],
                 \"tmpls\": [{\"name\": \"Card 1\", \"ord\": 0, \"qfmt\": \"{{Front}}\", \"afmt\": \"{{Back}}\"},
                             {\"name\": \"Card 2\", \"ord\": 1, \"qfmt\": \"{{Back}}\", \"afmt\": \"{{Front}}\"}]}}',
               decks = '{\"1\": {\"id\": 1, \"name\": \"Medicine\"}}';",
        )
        .unwrap();
        c.execute(
            "INSERT INTO notes VALUES (1700000000000, ?1, ?2, ?3, '', 'heart' || char(31) || 'pumps blood')",
            rusqlite::params![guid, mid, modified_s],
        )
        .unwrap();
        c.execute("INSERT INTO cards VALUES (200, 1700000000000, 1, 0, 0, 0)", []).unwrap();
        if mid == 8 {
            c.execute("INSERT INTO cards VALUES (201, 1700000000000, 1, 1, 0, 0)", []).unwrap();
        }
    })
}

#[test]
fn a_note_whose_type_changed_takes_its_new_kind_under_update() {
    let mut lib = library();
    let first = read_bytes(&one_note_package("g1", 5, 7), &Limits::DEFAULT).unwrap();
    import(&mut lib, &plan::build(&first, &HashMap::new(), Again::Update, NOW));
    let card = card_from(&lib, "g1");
    assert_eq!(lib.card(card).unwrap().unwrap().kind, CardKind::Basic);

    let second = read_bytes(&one_note_package("g1", 9, 8), &Limits::DEFAULT).unwrap();
    let plan = plan::build(&second, &known(&lib), Again::Update, NOW);
    assert_eq!(plan.again.as_ref().unwrap().changed, 1);
    import(&mut lib, &plan);
    assert_eq!(lib.card(card).unwrap().unwrap().kind, CardKind::Reversed);
}

#[test]
fn a_card_deleted_in_kata_is_listed_not_brought_back() {
    let (mut lib, modern, updated) = imported_modern();
    let changed = changed_guids(&modern, &updated);
    let gone = card_from(&lib, &changed[2]);
    lib.delete(EntityRef::Card(gone)).unwrap();
    for again in [Again::Update, Again::Replace, Again::AddNewOnly] {
        let plan = plan::build(&updated, &known(&lib), again, NOW);
        assert_eq!(plan.again.as_ref().unwrap().deleted_in_kata, 1);
        assert!(plan.cards.iter().all(|c| c.card.matched != Some(gone)));
        // Nor does it come back as a new card.
        assert_eq!(plan.cards.iter().filter(|c| c.card.matched.is_none()).count(), 12);
    }
    let plan = plan::build(&updated, &known(&lib), Again::Replace, NOW);
    import(&mut lib, &plan);
    assert!(lib.card(gone).unwrap().is_none());
    assert_eq!(live_cards(&lib), 291);
}

#[test]
fn another_files_same_deck_names_go_to_its_own_collection() {
    let (mut lib, _, _) = imported_modern();
    let other = read_bytes(&one_note_package("other-guid", 5, 7), &Limits::DEFAULT).unwrap();
    let plan = plan::build(&other, &known(&lib), Again::Update, NOW);
    assert_eq!(plan.decks.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["Medicine"]);
    import(&mut lib, &plan);
    let collections = lib.collections().unwrap();
    assert_eq!(collections.len(), 2);
    let medicine: HashSet<_> = lib
        .decks(&Day::utc(NOW))
        .unwrap()
        .into_iter()
        .filter(|d| d.name == "Medicine")
        .map(|d| d.collection)
        .collect();
    assert_eq!(medicine.len(), 2, "a Medicine deck in each collection");
}

fn text_plan(name: &str, known: &HashMap<String, SourceState>) -> ImportPlan {
    let source = text::read(&std::fs::read(fixture(name)).unwrap(), name);
    let roles = text::guess_roles(&source.rows, source.header);
    plan::build_text(&source, &roles, CardKind::Basic, known)
}

#[test]
fn the_quizlet_plan_skips_an_empty_back_and_a_repeat() {
    let plan = text_plan("quizlet-export.txt", &HashMap::new());
    assert_eq!(plan.cards.len(), 10, "10 of 12 rows ready");
    assert_eq!(skipped(&plan, SkipWhy::EmptyBack), 1);
    assert_eq!(skipped(&plan, SkipWhy::Repeat), 1);
    let first = &plan.cards[0].card;
    assert_eq!((first.new.front.as_str(), first.new.kind), ("photosynthesis", CardKind::Basic));
    assert!(first.source.as_ref().is_some_and(|s| s.id.starts_with("row:")), "a row is marked with its key");
    assert_eq!(plan.collection, ImportCollection::New("quizlet-export".into()));
}

#[test]
fn the_spreadsheet_plan_reads_tags() {
    let plan = text_plan("cs-terms.csv", &HashMap::new());
    assert_eq!(plan.cards.len(), 6);
    let first = &plan.cards[0].card.new;
    assert_eq!(first.tags, ["algorithms"]);
    assert_eq!(first.back, "**O(log n)**", "a cell's HTML is converted");
    assert_eq!(
        plan.cards[5].card.new.back,
        "Two keys mapping to the same bucket.\nHandled by chaining or open addressing."
    );
}

#[test]
fn rows_already_here_are_known_by_their_key_however_their_cards_read() {
    let first = text_plan("quizlet-export.txt", &HashMap::new());
    let keys: Vec<String> = first.cards.iter().map(|c| c.card.source.as_ref().unwrap().id.clone()).collect();
    let prefix = plan::row_prefix("Quizlet-Export").unwrap();
    assert!(keys.iter().all(|k| k.starts_with(&prefix) && k.len() <= 200), "{keys:?}");
    assert_eq!(keys.iter().collect::<HashSet<_>>().len(), keys.len(), "each row its own key");
    let state = |collection, deleted| SourceState {
        card: CardId::new(),
        collection,
        version: 0,
        answers_to: 0,
        edited_since: false,
        deleted,
        undone: std::collections::HashSet::new(),
    };
    let (most, fewer) = (CollectionId::new(), CollectionId::new());
    let known = HashMap::from([
        (keys[0].clone(), state(Some(fewer), false)),
        (keys[1].clone(), state(Some(most), false)),
        (keys[2].clone(), state(Some(most), false)),
        (keys[3].clone(), state(Some(fewer), true)),
    ]);
    let again = text_plan("quizlet-export.txt", &known);
    assert_eq!(again.cards.len(), first.cards.len() - 4);
    assert_eq!(skipped(&again, SkipWhy::AlreadyHere), 3);
    assert_eq!(skipped(&again, SkipWhy::DeletedHere), 1, "a row deleted here stays deleted");
    assert!(matches!(again.collection, ImportCollection::Existing(c) if c == most));
}

#[test]
fn pasted_rows_and_notes_are_keyed_by_what_they_hold() {
    let source = text::read(b"hola,hello\n", "");
    let roles = text::guess_roles(&source.rows, source.header);
    let pasted = plan::build_text(&source, &roles, CardKind::Basic, &HashMap::new());
    assert!(pasted.cards[0].card.source.is_none(), "pasted text has no name to match by");
    let notes = notes::read("hola::hello\n\nadios::goodbye\n", "words.md");
    let first = plan::build_notes(&notes, &HashMap::new());
    let key = first.cards[0].card.source.as_ref().unwrap().id.clone();
    let state = SourceState {
        card: CardId::new(),
        collection: None,
        version: 0,
        answers_to: 0,
        edited_since: false,
        deleted: false,
        undone: std::collections::HashSet::new(),
    };
    let again = plan::build_notes(&notes, &HashMap::from([(key, state)]));
    assert_eq!((again.cards.len(), skipped(&again, SkipWhy::AlreadyHere)), (1, 1));
}

#[test]
fn the_notes_plan_reads() {
    let source =
        notes::read(&std::fs::read_to_string(fixture("obsidian-notes.md")).unwrap(), "obsidian-notes.md");
    let plan = plan::build_notes(&source, &HashMap::new());
    assert_eq!(plan.cards.len(), source.cards.len());
    assert!(plan.cards.iter().any(|c| c.card.new.kind == CardKind::Cloze));
}

/// A package of Basic (7), Basic (optional reversed card) (8) and Cloze (9)
/// notes in deck 1, "Words", built by `sql`.
fn package_of(sql: &str) -> Package {
    let sql = sql.to_string();
    let bytes = legacy_with(move |c| {
        c.execute_batch(LEGACY_SCHEMA).unwrap();
        c.execute_batch(
            "UPDATE col SET models = '{\"7\": {\"id\": 7, \"name\": \"Basic\", \"type\": 0, \"css\": \"\",
                 \"flds\": [{\"name\": \"Front\", \"ord\": 0}, {\"name\": \"Back\", \"ord\": 1}],
                 \"tmpls\": [{\"name\": \"Card 1\", \"ord\": 0, \"qfmt\": \"{{Front}}\", \"afmt\": \"{{Back}}\"}]},
               \"8\": {\"id\": 8, \"name\": \"Basic (optional reversed card)\", \"type\": 0, \"css\": \"\",
                 \"flds\": [{\"name\": \"Front\", \"ord\": 0}, {\"name\": \"Back\", \"ord\": 1}],
                 \"tmpls\": [{\"name\": \"Card 1\", \"ord\": 0, \"qfmt\": \"{{Front}}\", \"afmt\": \"{{Back}}\"},
                             {\"name\": \"Card 2\", \"ord\": 1, \"qfmt\": \"{{Back}}\", \"afmt\": \"{{Front}}\"}]},
               \"9\": {\"id\": 9, \"name\": \"Cloze\", \"type\": 1, \"css\": \"\",
                 \"flds\": [{\"name\": \"Text\", \"ord\": 0}, {\"name\": \"Back Extra\", \"ord\": 1}],
                 \"tmpls\": [{\"name\": \"Cloze\", \"ord\": 0, \"qfmt\": \"{{cloze:Text}}\", \"afmt\": \"{{cloze:Text}}<br>{{Back Extra}}\"}]}}',
               decks = '{\"1\": {\"id\": 1, \"name\": \"Words\"}}';",
        )
        .unwrap();
        c.execute_batch(&sql).unwrap();
    });
    read_bytes(&bytes, &Limits::DEFAULT).unwrap()
}

#[test]
fn a_reverse_the_note_never_made_stays_one_sided() {
    let package = package_of(
        "INSERT INTO notes VALUES (1, 'g1', 8, 5, '', 'chat' || char(31) || 'cat');
         INSERT INTO cards VALUES (10, 1, 1, 0, 0, 0);
         INSERT INTO notes VALUES (2, 'g2', 8, 5, '', 'chien' || char(31) || 'dog');
         INSERT INTO cards VALUES (20, 2, 1, 0, 0, 0);
         INSERT INTO cards VALUES (21, 2, 1, 1, 0, 0);",
    );
    let plan = plan::build(&package, &HashMap::new(), Again::Update, NOW);
    let kinds: Vec<CardKind> = plan.cards.iter().map(|c| c.card.new.kind).collect();
    assert_eq!(kinds, [CardKind::Basic, CardKind::Reversed]);
}

#[test]
fn a_repeated_note_an_empty_front_and_a_bad_id_are_skipped() {
    let long = "x".repeat(300);
    let package = package_of(&format!(
        "INSERT INTO notes VALUES (1, 'g1', 7, 5, '', 'chat' || char(31) || 'cat');
         INSERT INTO cards VALUES (10, 1, 1, 0, 0, 0);
         INSERT INTO notes VALUES (2, 'g1', 7, 5, '', 'chien' || char(31) || 'dog');
         INSERT INTO cards VALUES (20, 2, 1, 0, 0, 0);
         INSERT INTO notes VALUES (3, 'g3', 7, 5, '', '  ' || char(31) || 'nothing in front');
         INSERT INTO cards VALUES (30, 3, 1, 0, 0, 0);
         INSERT INTO notes VALUES (4, '{long}', 7, 5, '', 'long' || char(31) || 'id');
         INSERT INTO cards VALUES (40, 4, 1, 0, 0, 0);
         INSERT INTO notes VALUES (5, 'g5', 7, 5, '', 'no' || char(31) || 'cards');"
    ));
    let plan = plan::build(&package, &HashMap::new(), Again::Update, NOW);
    let fronts: Vec<&str> = plan.cards.iter().map(|c| c.card.new.front.as_str()).collect();
    assert_eq!(fronts, ["chat"]);
    for why in [SkipWhy::Repeat, SkipWhy::EmptyFront, SkipWhy::BadId, SkipWhy::NoCards] {
        assert_eq!(skipped(&plan, why), 1, "{why:?}");
    }
}

#[test]
fn answers_to_a_cloze_since_removed_are_left_out() {
    let package = package_of(
        "INSERT INTO notes VALUES (1, 'g1', 9, 5, '', '{{c1::Paris}} is in France' || char(31) || 'capital');
         INSERT INTO cards VALUES (10, 1, 1, 0, 2, 0);
         INSERT INTO cards VALUES (11, 1, 1, 1, 2, 0);
         INSERT INTO revlog VALUES (1700000100000, 10, 3, 4000, 1);
         INSERT INTO revlog VALUES (1700000200000, 11, 3, 4000, 1);",
    );
    let plan = plan::build(&package, &HashMap::new(), Again::Update, NOW);
    let card = &plan.cards[0].card;
    assert_eq!(card.new.kind, CardKind::Cloze);
    assert_eq!(card.new.extra, "capital", "a cloze's Back Extra is its extra");
    let keys: Vec<_> = card.reviews.iter().map(|r| r.key).collect();
    assert_eq!(keys, [kata_core::ids::PromptKey::Cloze(1.try_into().unwrap())]);
}

#[test]
fn a_row_with_a_cloze_is_a_cloze_card_and_extras_keep_their_heading() {
    let source = text::TextSource {
        source: "Spreadsheet",
        name: "made-up".into(),
        rows: vec![
            vec!["Front".into(), "Back".into(), "Note".into()],
            vec!["{{c1::Paris}} is in France".into(), String::new(), "a capital".into()],
            vec!["chat".into(), "cat".into(), String::new()],
        ],
        separator: Some(text::Separator::Comma),
        header: true,
        html: None,
    };
    let roles = [text::Role::Front, text::Role::Back, text::Role::Extra];
    let plan = plan::build_text(&source, &roles, CardKind::Basic, &HashMap::new());
    let cards: Vec<_> = plan.cards.iter().map(|c| (c.card.new.kind, c.card.new.extra.as_str())).collect();
    assert_eq!(cards, [(CardKind::Cloze, "**Note**\n\na capital"), (CardKind::Basic, "")]);
}

#[test]
fn only_answers_the_file_gained_come_in_and_not_under_add_new_only() {
    let first = "INSERT INTO notes VALUES (1, 'g1', 7, 5, '', 'chat' || char(31) || 'cat');
         INSERT INTO cards VALUES (10, 1, 1, 0, 2, 0);
         INSERT INTO revlog VALUES (1700000100000, 10, 3, 4000, 1);";
    let mut lib = library();
    import(&mut lib, &plan::build(&package_of(first), &HashMap::new(), Again::Update, NOW));
    let later = package_of(&format!("{first}\nINSERT INTO revlog VALUES (1700000900000, 10, 1, 4000, 1);"));
    for (again, gained) in [(Again::Update, 1), (Again::Replace, 1), (Again::AddNewOnly, 0)] {
        let plan = plan::build(&later, &known(&lib), again, NOW);
        assert_eq!(plan.again.as_ref().unwrap().new_answers, gained, "{again:?}");
        let times: Vec<i64> =
            plan.cards.iter().flat_map(|c| c.card.reviews.iter().map(|r| r.at_ms)).collect();
        assert_eq!(times, if gained == 1 { vec![1_700_000_900_000] } else { vec![] }, "{again:?}");
        assert!(plan.cards.iter().all(|c| !c.card.take_fields), "the file's note is unchanged");
    }
}

#[test]
fn prose_paragraphs_are_not_called_empty_fronts() {
    let source = notes::read("Q::\n\nJust some prose here.", "n.md");
    assert_eq!(source.skipped, 1, "the prose");
    let plan = plan::build_notes(&source, &HashMap::new());
    assert_eq!(plan.skipped, [(SkipWhy::EmptyBack, 1)]);
}

#[test]
fn a_mochi_card_without_an_id_is_never_matched_by_place() {
    let data =
        r#"{:cards [{:content "a\n---\nb"} {:id " " :content "c\n---\nd"} {:id "e1" :content "e\n---\nf"}]}"#;
    let dir = tempfile::tempdir().unwrap();
    let file = common::write(
        dir.path(),
        "made-up.mochi",
        &common::zip(&[common::Entry::stored("data.edn", data.as_bytes().to_vec())]),
    );
    let package = kata_import::mochi::read(&file, &Limits::DEFAULT).unwrap();
    // Each file's first card without an id would otherwise be `mochi:1`,
    // matching another file's card with no id.
    let plan = plan::build(&package, &HashMap::new(), Again::AddNewOnly, NOW);
    assert_eq!(plan.cards.len(), 1);
    assert_eq!(skipped(&plan, SkipWhy::BadId), 2);
}

#[test]
fn a_listed_image_the_package_lacks_is_planned_as_missing() {
    // Both kinds of media list name cat.png in entry 0, which the package lacks.
    let lists = [br#"{"0": "cat.png", "1": "dog.png"}"#.to_vec(), proto_media_list(&["cat.png", "dog.png"])];
    let note = [(r#"<img src="cat.png"><img src="dog.png">"#.to_string(), "pets".to_string())];
    for list in lists {
        let bytes = with_media_list(&basic_package(&note), list, vec![Entry::stored("1", vec![1])]);
        let package = read_bytes(&bytes, &Limits::DEFAULT).unwrap();
        let plan = plan::build(&package, &HashMap::new(), Again::Update, NOW);
        assert_eq!(plan.media.images, 1);
        assert_eq!(
            plan.media.entries.iter().collect::<Vec<_>>(),
            [(&"dog.png".to_string(), &"1".to_string())]
        );
        let missing: Vec<&str> = plan
            .media
            .not_kept
            .iter()
            .filter(|(_, w)| *w == plan::Why::Missing)
            .map(|(n, _)| n.as_str())
            .collect();
        assert_eq!(missing, ["cat.png"]);
    }
}

#[test]
fn replace_takes_an_older_export() {
    let mut lib = library();
    let newer = read_bytes(&one_note_package("g1", 9, 7), &Limits::DEFAULT).unwrap();
    import(&mut lib, &plan::build(&newer, &HashMap::new(), Again::Update, NOW));
    let older = read_bytes(&one_note_package("g1", 5, 7), &Limits::DEFAULT).unwrap();

    let plan = plan::build(&older, &known(&lib), Again::Update, NOW);
    assert!(plan.cards.is_empty(), "Update never takes an older version");

    let plan = plan::build(&older, &known(&lib), Again::Replace, NOW);
    assert_eq!(plan.cards.iter().map(|c| c.card.take_fields).collect::<Vec<_>>(), [true]);
    import(&mut lib, &plan);
    assert_eq!(known(&lib)["anki:g1"].version, 5, "the card holds the file's version");
}

#[test]
fn distinct_guids_stay_distinct() {
    let package = package_of(
        "INSERT INTO notes VALUES (1, 'abc', 7, 5, '', 'one' || char(31) || '1');
         INSERT INTO cards VALUES (10, 1, 1, 0, 0, 0);
         INSERT INTO notes VALUES (2, 'anki:abc', 7, 5, '', 'two' || char(31) || '2');
         INSERT INTO cards VALUES (20, 2, 1, 0, 0, 0);",
    );
    let plan = plan::build(&package, &HashMap::new(), Again::Update, NOW);
    let ids: Vec<&str> = plan.cards.iter().map(|c| c.card.source.as_ref().unwrap().id.as_str()).collect();
    assert_eq!(ids, ["anki:abc", "anki:anki:abc"]);
    assert_eq!(skipped(&plan, SkipWhy::Repeat), 0);
}

#[test]
fn a_cloze_ordinal_past_u16_is_ignored() {
    let package = package_of(
        "INSERT INTO notes VALUES (1, 'g1', 9, 5, '', '{{c1::Paris}} is in France' || char(31) || '');
         INSERT INTO cards VALUES (10, 1, 1, 0, 2, 0);
         INSERT INTO cards VALUES (11, 1, 1, 4294967295, 2, 0);
         INSERT INTO cards VALUES (12, 1, 1, 65536, 2, 0);
         INSERT INTO revlog VALUES (1700000100000, 10, 3, 4000, 1);
         INSERT INTO revlog VALUES (1700000200000, 11, 3, 4000, 1);
         INSERT INTO revlog VALUES (1700000300000, 12, 3, 4000, 1);",
    );
    let plan = plan::build(&package, &HashMap::new(), Again::Update, NOW);
    let keys: Vec<_> = plan.cards[0].card.reviews.iter().map(|r| r.key).collect();
    assert_eq!(keys, [kata_core::ids::PromptKey::Cloze(1.try_into().unwrap())]);
}

fn template(front: &str, back: &str) -> kata_import::Template {
    kata_import::Template { name: "Card".into(), front: front.into(), back: back.into() }
}

/// A made-up package of one note type and one note with two cards, the
/// first answered once.
fn two_card_note(
    name: &str,
    fields: &[&str],
    templates: Vec<kata_import::Template>,
    values: &[&str],
) -> Package {
    let strings = |s: &[&str]| s.iter().map(ToString::to_string).collect::<Vec<_>>();
    let card = |id, ord| kata_import::SourceCard {
        id,
        note: 1,
        deck: 1,
        ord,
        state: kata_import::SourceState::Review,
        suspended: false,
    };
    Package {
        source: kata_import::SourceKind::Anki,
        name: "made-up".into(),
        decks: [(1, vec!["Words".to_string()])].into(),
        types: [(
            8,
            kata_import::NoteType {
                name: name.into(),
                fields: strings(fields),
                templates,
                css: String::new(),
                cloze: false,
            },
        )]
        .into(),
        notes: vec![kata_import::Note {
            id: 1,
            guid: "g1".into(),
            mid: 8,
            modified_s: 5,
            fields: strings(values),
            tags: Vec::new(),
        }],
        cards: vec![card(10, 0), card(11, 1)],
        reviews: vec![kata_import::SourceReview {
            card: 10,
            at_ms: 1_700_000_100_000,
            grade: 1,
            duration_ms: 4_000,
            kind: 1,
        }],
        media: std::collections::BTreeMap::new(),
        skipped: Vec::new(),
    }
}

#[test]
fn reversed_sides_follow_the_first_template() {
    // The fields are in the other order from what the first card asks.
    let package = two_card_note(
        "Vocab",
        &["Answer", "Question"],
        vec![template("{{Question}}", "{{FrontSide}}<hr>{{Answer}}"), template("{{Answer}}", "{{Question}}")],
        &["cat", "chat"],
    );
    let plan = plan::build(&package, &HashMap::new(), Again::Update, NOW);
    let card = &plan.cards[0].card;
    assert_eq!(card.new.kind, CardKind::Reversed);
    assert_eq!((card.new.front.as_str(), card.new.back.as_str()), ("chat", "cat"));
    let keys: Vec<_> = card.reviews.iter().map(|r| r.key).collect();
    assert_eq!(keys, [kata_core::ids::PromptKey::Front], "the first card's answer asks from chat");
    assert_eq!(
        plan.types[0].fields,
        [("Answer".to_string(), Side::Back), ("Question".to_string(), Side::Front)]
    );
}

#[test]
fn the_add_reverse_switch_is_left_out() {
    let package = two_card_note(
        "Basic (optional reversed card)",
        &["Front", "Back", "Add Reverse"],
        vec![
            template("{{Front}}", "{{FrontSide}}<hr id=answer>{{Back}}"),
            template("{{#Add Reverse}}{{Back}}{{/Add Reverse}}", "{{FrontSide}}<hr id=answer>{{Front}}"),
        ],
        &["chat", "cat", "y"],
    );
    let plan = plan::build(&package, &HashMap::new(), Again::Update, NOW);
    let card = &plan.cards[0].card;
    assert_eq!(
        (card.new.kind, card.new.back.as_str(), card.new.extra.as_str()),
        (CardKind::Reversed, "cat", "")
    );
    assert_eq!(plan.types[0].fields[2], ("Add Reverse".to_string(), Side::Out));
}

/// Rows of two cells, front and back, as pasted text.
fn rows(rows: &[[&str; 2]]) -> text::TextSource {
    text::TextSource {
        source: "Text",
        name: "made-up".into(),
        rows: rows.iter().map(|r| r.iter().map(ToString::to_string).collect()).collect(),
        separator: Some(text::Separator::Tab),
        header: false,
        html: None,
    }
}

fn plan_rows(source: &text::TextSource) -> ImportPlan {
    plan::build_text(source, &[text::Role::Front, text::Role::Back], CardKind::Basic, &HashMap::new())
}

#[test]
fn a_row_whose_cloze_makes_no_prompt_is_skipped() {
    let plan = plan_rows(&rows(&[
        ["{{c0::x}} is numbered 0", ""],
        ["{{c1::never closed", ""],
        ["{{c1::Paris}}", ""],
    ]));
    let fronts: Vec<&str> = plan.cards.iter().map(|c| c.card.new.front.as_str()).collect();
    assert_eq!(fronts, ["{{c1::Paris}}"]);
    assert_eq!(skipped(&plan, SkipWhy::NoCloze), 2);
}

#[test]
fn rows_differing_only_by_an_inline_image_both_come_in() {
    let plan = plan_rows(&rows(&[
        ["Flag", "<img src=\"data:image/png;base64,AAAAAAAA\">"],
        ["Flag", "<img src=\"data:image/png;base64,BBBBBBBB\">"],
        ["Flag", "<img src=\"data:image/png;base64,AAAAAAAA\">"],
    ]));
    assert_eq!(plan.cards.len(), 2);
    assert_eq!(skipped(&plan, SkipWhy::Repeat), 1, "the same image again is a repeat");
}

#[test]
fn a_plain_cell_with_angle_brackets_keeps_them() {
    let plan = plan_rows(&rows(&[
        ["Vec<String>", "a growable list"],
        ["if a<b then", "x"],
        ["a <b>bold</b> word", "y"],
        ["one<br>two", "z"],
        ["<img src=\"data:image/png;base64,AAAAAAAA\" alt=\"i\">", "w"],
    ]));
    let fronts: Vec<&str> = plan.cards.iter().map(|c| c.card.new.front.as_str()).collect();
    assert_eq!(fronts[0], "Vec\\<String>");
    assert_eq!(fronts[1], "if a\\<b then");
    assert_eq!(fronts[2], "a **bold** word");
    assert_eq!(fronts[3], "one\ntwo");
    assert_eq!(fronts[4], "![i](inline:0)");
}

#[test]
fn an_edit_made_after_planning_is_kept_under_update() {
    let (mut lib, modern, updated) = imported_modern();
    let changed = changed_guids(&modern, &updated);
    let card = card_from(&lib, &changed[0]);
    let update = plan::build(&updated, &known(&lib), Again::Update, NOW);
    let replace = plan::build(&updated, &known(&lib), Again::Replace, NOW);
    // Edited after both plans were built, before they are written.
    lib.edit_card(card, vec![CardField::Back("my own answer".into())]).unwrap();
    import(&mut lib, &update);
    assert_eq!(lib.card(card).unwrap().unwrap().back, "my own answer", "Update keeps the edit");
    import(&mut lib, &replace);
    assert_ne!(lib.card(card).unwrap().unwrap().back, "my own answer", "Replace takes the file's");
}

#[test]
fn a_hint_of_the_back_on_the_first_card_keeps_it_on_the_back() {
    let package = two_card_note(
        "Vocab with a hint",
        &["Front", "Back"],
        vec![template("{{Front}} {{hint:Back}}", "{{Back}}"), template("{{Back}}", "{{Front}}")],
        &["cat", "chat"],
    );
    let plan = plan::build(&package, &HashMap::new(), Again::Update, NOW);
    let card = &plan.cards[0].card;
    assert_eq!(
        (card.new.kind, card.new.front.as_str(), card.new.back.as_str()),
        (CardKind::Reversed, "cat", "chat")
    );
}

#[test]
fn more_elements_bare_attributes_and_spaced_tags_are_html() {
    let plan = plan_rows(&rows(&[
        ["<ruby>漢字<rt>かんじ</rt></ruby>", "kanji"],
        ["<td nowrap>z</td>", "a cell"],
        ["<p >spaced</p>", "a paragraph"],
        ["<td nowrap colspan=2>wide</td>", "two attributes"],
        ["if a<b then x and p<q", "plain"],
    ]));
    let fronts: Vec<&str> = plan.cards.iter().map(|c| c.card.new.front.as_str()).collect();
    for front in &fronts[..4] {
        assert!(!front.contains("\\<"), "read as text: {front}");
        assert!(!front.contains("nowrap") && !front.contains("ruby") && !front.contains("<p"), "{front}");
    }
    assert_eq!(fronts[4], "if a\\<b then x and p\\<q");
}

#[test]
fn generics_and_maths_with_angle_brackets_stay_plain() {
    let cells = [
        ("a<b and b>c", "a\\<b and b>c"),
        ("p<q or q>r", "p\\<q or q>r"),
        ("Option<Header>", "Option\\<Header>"),
        ("List<Section>", "List\\<Section>"),
        ("Vec<Source>", "Vec\\<Source>"),
        ("Option<Span>", "Option\\<Span>"),
        ("The <summary> tag", "The \\<summary> tag"),
    ];
    let plan = plan_rows(&rows(&cells.map(|(cell, _)| [cell, "back"])));
    let fronts: Vec<&str> = plan.cards.iter().map(|c| c.card.new.front.as_str()).collect();
    assert_eq!(fronts, cells.map(|(_, front)| front));
}

#[test]
fn html_with_loose_close_tags_or_unclosed_paragraphs_is_html() {
    let plan = plan_rows(&rows(&[
        ["<p>one<p>two", "paragraphs left open"],
        ["<li>a<li>b", "items left open"],
        ["<B>x</b>", "mixed case"],
        ["<b>x</b >", "a space before the close"],
        ["<Div>a</Div>", "title case, closed"],
    ]));
    let fronts: Vec<&str> = plan.cards.iter().map(|c| c.card.new.front.as_str()).collect();
    assert_eq!(fronts.len(), 5, "{fronts:?}");
    for front in fronts {
        assert!(!front.contains('<'), "read as text: {front}");
    }
}

#[test]
fn prose_about_html_tags_stays_text() {
    let cells = [
        "Block elements: <p>, <li>, <div>",
        "What is the difference between <p> and <P>?",
        "x<li>y<li>z",
        "Use <Div> and close it with </div>",
    ];
    let plan = plan_rows(&rows(&cells.map(|cell| [cell, "back"])));
    let fronts: Vec<&str> = plan.cards.iter().map(|c| c.card.new.front.as_str()).collect();
    assert_eq!(fronts.len(), cells.len(), "{fronts:?}");
    for (front, cell) in fronts.iter().zip(cells) {
        assert_eq!(front.replace('\\', ""), cell, "read as HTML");
    }
}

#[test]
fn entities_are_read_only_when_the_export_says_its_cells_are_html() {
    let fronts = |html: Option<bool>| {
        let mut source = rows(&[["Tom &amp; Jerry", "cartoon"], ["if x &lt; 5", "small"]]);
        source.html = html;
        plan_rows(&source).cards.iter().map(|c| c.card.new.front.clone()).collect::<Vec<_>>()
    };
    assert_eq!(fronts(Some(true)), ["Tom & Jerry", "if x \\< 5"]);
    assert_eq!(fronts(None), ["Tom \\&amp; Jerry", "if x \\&lt; 5"]);
    let mut source = rows(&[["<b>tag</b>", "x"]]);
    source.html = Some(false);
    assert_eq!(plan_rows(&source).cards[0].card.new.front, "\\<b>tag\\</b>");
}

#[test]
fn mochi_markdown_keeps_its_shape_and_its_hidden_text() {
    let package = kata_import::mochi::read(&fixture("sample.mochi"), &Limits::DEFAULT).unwrap();
    let plan = plan::build(&package, &HashMap::new(), Again::Update, NOW);
    assert!(
        !plan.skipped.iter().any(|(why, _)| *why == SkipWhy::NoCloze),
        "hidden text becomes clozes: {:?}",
        plan.skipped
    );
    let fronts: Vec<&str> = plan.cards.iter().map(|c| c.card.new.front.as_str()).collect();
    // `{{1::x}}` keeps its group; `{{x}}` hides with the next group free.
    assert!(
        fronts.iter().any(|f| f.contains("{{c1::goroutine}}") && f.contains("{{c2::channel}}")),
        "{fronts:?}"
    );
    assert!(fronts.iter().any(|f| f.contains("{{c1::nucleus}}")), "{fronts:?}");
    // Markdown stays Markdown: a code block keeps its lines, a heading its mark.
    assert!(fronts.iter().any(|f| f.contains("```go\nfor i := range 3")), "{fronts:?}");
    let all: Vec<String> =
        plan.cards.iter().map(|c| format!("{}\n{}", c.card.new.front, c.card.new.back)).collect();
    assert!(all.iter().any(|t| t.contains("# Defer")), "{all:?}");
    assert!(!all.iter().any(|t| t.contains("\\#")), "{all:?}");
    // Attachments, old and new, are linked for the import to store; a link
    // to another Mochi card keeps its words.
    assert!(all.iter().any(|t| t.contains("![Cell](cell.png)")), "{all:?}");
    assert!(all.iter().any(|t| t.contains("](mito.png)")), "{all:?}");
    assert!(!all.iter().any(|t| t.contains("@media") || t.contains("[[")), "{all:?}");
    assert!(plan.cards.iter().any(|c| c.images.contains(&"mito.png".to_string())));
}

#[test]
fn a_file_imported_again_after_its_collection_was_deleted_comes_in() {
    let mut lib = library();
    let modern = read("sample-modern.apkg");
    let first = plan::build(&modern, &HashMap::new(), Again::Update, NOW);
    import(&mut lib, &first);
    let ImportCollection::Existing(collection) =
        plan::build(&modern, &known(&lib), Again::Update, NOW).collection
    else {
        panic!("imported once, the file joins its collection");
    };
    lib.delete(EntityRef::Collection(collection)).unwrap();

    let again = plan::build(&modern, &known(&lib), Again::Update, NOW);
    assert!(matches!(again.collection, ImportCollection::New(_)), "{:?}", again.collection);
    let cards = again.cards.iter().map(|c| c.card.clone()).collect();
    lib.import_batch(&ImportBatch { collection: again.collection.clone(), cards, started_ms: NOW })
        .expect("the import writes");
}

#[test]
fn mochi_history_stays_when_hidden_groups_start_above_one() {
    let data = r#"{:cards [{:id "m1" :content "{{2::a}} and {{5::b}}\n---\nback"
                            :reviews [{:date #inst "2026-01-02T00:00:00Z" :remembered? true :duration 4}]}]}"#;
    let dir = tempfile::tempdir().unwrap();
    let file = common::write(
        dir.path(),
        "made-up.mochi",
        &common::zip(&[common::Entry::stored("data.edn", data.as_bytes().to_vec())]),
    );
    let package = kata_import::mochi::read(&file, &Limits::DEFAULT).unwrap();
    let ords: Vec<u32> = package.cards.iter().map(|c| c.ord).collect();
    assert_eq!(ords, [1, 4], "one card for each group the Markdown holds");
    let plan = plan::build(&package, &HashMap::new(), Again::AddNewOnly, NOW);
    let keys: Vec<_> = plan.cards[0].card.reviews.iter().map(|r| r.key).collect();
    assert_eq!(
        keys,
        [kata_core::ids::PromptKey::Cloze(2.try_into().unwrap())],
        "{}",
        plan.cards[0].card.new.front
    );
}

#[test]
fn a_notes_card_with_no_front_is_listed_however_it_starts() {
    for markdown in ["::Back", " ::Back", "?\nBack"] {
        let source = notes::read(markdown, "n.md");
        let plan = plan::build_notes(&source, &HashMap::new());
        assert_eq!(plan.skipped, [(SkipWhy::EmptyFront, 1)], "{markdown:?}");
    }
}

#[test]
fn a_row_keeps_its_key_whatever_its_columns_are_taken_for() {
    let source = text::read(b"Term,Definition,Notes\nhola,hello,informal\nadios,goodbye,\n", "words.csv");
    let keys = |roles: &[text::Role]| -> Vec<String> {
        plan::build_text(&source, roles, CardKind::Basic, &HashMap::new())
            .cards
            .iter()
            .map(|c| c.card.source.as_ref().unwrap().id.clone())
            .collect()
    };
    let guessed = keys(&text::guess_roles(&source.rows, source.header));
    assert_eq!(guessed, keys(&[text::Role::Front, text::Role::Back, text::Role::Skip]));
    assert_eq!(guessed, keys(&[text::Role::Back, text::Role::Front, text::Role::Extra]));
}

#[test]
fn a_repeat_download_of_a_file_is_the_same_file() {
    assert_eq!(plan::row_prefix("words (1)"), plan::row_prefix("Words"));
    assert_eq!(plan::row_prefix("words (12)"), plan::row_prefix("words"));
    assert_ne!(plan::row_prefix("Chapter 2"), plan::row_prefix("Chapter"));
    assert_ne!(plan::row_prefix("(1)"), None);
}

#[test]
fn a_tags_column_taken_another_way_keeps_its_rows_keys() {
    use text::Role::{Back, Extra, Front, Skip, Tags};
    let source = text::read(b"Front,Back,Tags\nq,a,t1\n", "words.csv");
    let key = |roles: &[text::Role]| {
        plan::build_text(&source, roles, CardKind::Basic, &HashMap::new()).cards[0]
            .card
            .source
            .clone()
            .unwrap()
            .id
    };
    let default = key(&[Front, Back, Tags]);
    assert_eq!(key(&[Front, Back, Extra]), default);
    assert_eq!(key(&[Front, Back, Skip]), default);
}

#[test]
fn a_rows_deck_and_tags_are_not_part_of_its_key() {
    let key = |file: &str| -> String {
        let source = text::read(file.as_bytes(), "words.txt");
        let roles = text::guess_roles(&source.rows, source.header);
        plan::build_text(&source, &roles, CardKind::Basic, &HashMap::new()).cards[0]
            .card
            .source
            .as_ref()
            .unwrap()
            .id
            .clone()
    };
    let before =
        key("#separator:tab\n#html:false\n#deck column:3\n#tags column:4\nhola\thello\tSpanish\tverb\n");
    assert_eq!(
        before,
        key(
            "#separator:tab\n#html:false\n#deck column:3\n#tags column:4\nhola\thello\tSpanish::Vocab\tverb common\n"
        )
    );
    assert_ne!(
        before,
        key("#separator:tab\n#html:false\n#deck column:3\n#tags column:4\nhola\thi\tSpanish\tverb\n")
    );
    let sheet = |tags: &str| key(&format!("Term,Definition,Tags\nhola,hello,{tags}\n"));
    assert_eq!(sheet("verb"), sheet("verb common"));
}
