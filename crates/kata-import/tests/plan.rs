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
use kata_core::store::{HeldAnswers, ImportBatch, ImportCollection, Library, SourceState};
use kata_import::plan::{
    self, Added, Again, Choices, DeckRow, ImportPlan, RowChoice, Side, SkipWhy, TagChoice, TextAs, Tick,
};
use kata_import::{Limits, Package, notes, text};

/// 1 March 2027, after every answer in the fixtures.
const NOW: i64 = 1_803_945_600_000;

fn library() -> Library {
    Library::open_in_memory(Box::new(ManualClock::new(NOW))).unwrap()
}

/// Writes the plan's cards, as Task 6 will in batches, leaving out media.
fn import(lib: &mut Library, plan: &ImportPlan) {
    for into in [None].into_iter().chain((0..plan.collections.len()).map(Some)) {
        let cards: Vec<_> = plan.cards.iter().filter(|c| c.into == into).map(|c| c.card.clone()).collect();
        if !cards.is_empty() {
            let collection = into.map_or(ImportCollection::Nowhere, |at| plan.collections[at].clone());
            lib.import_batch(&ImportBatch { collection, cards, started_ms: NOW }).unwrap();
        }
    }
}

/// The one collection the plan's decks go to.
fn only(plan: &ImportPlan) -> &ImportCollection {
    assert_eq!(plan.collections.len(), 1, "{:?}", plan.collections);
    &plan.collections[0]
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
    assert_eq!(*only(&plan), ImportCollection::Nowhere);
    // Its 281 notes all come in, the image occlusion one as a picture card.
    assert_eq!(skipped(&plan, SkipWhy::ImageOcclusion), 0);
    assert_eq!(plan.cards.len(), 281);
    let pictures: Vec<_> = plan.cards.iter().filter(|c| c.card.new.kind == CardKind::Picture).collect();
    assert_eq!(pictures.len(), 1);
    assert_eq!(pictures[0].images, ["heart-diagram.png"]);
    assert!(
        pictures[0]
            .card
            .new
            .front
            .starts_with("Heart: name the labelled parts\n\n![](heart-diagram.png)\n\n{{c1::")
    );
    // A deck for each source deck holding a card, named by its path.
    let mut want = BTreeSet::new();
    for note in &package.notes {
        let first = package.cards.iter().filter(|c| c.note == note.id).min_by_key(|c| c.ord).unwrap();
        want.insert(package.decks[&first.deck].join(" › "));
    }
    let got: BTreeSet<String> = plan.decks.iter().map(|d| d.name.clone()).collect();
    assert_eq!(got, want);
    assert!(got.contains("Programming › Python"), "{got:?}");
    assert_eq!(plan.decks.iter().map(|d| d.cards).sum::<u32>(), 281);
    // The custom type is listed with its unused field left out.
    let code = plan.types.iter().find(|t| t.name == "Code card").unwrap();
    assert!(!code.stock);
    assert_eq!(code.kind, CardKind::Basic);
    assert!(code.fields.contains(&("Source".to_string(), Side::Out)), "{:?}", code.fields);
    let cloze = plan.types.iter().find(|t| t.name == "Cloze").unwrap();
    assert!(cloze.stock);
    assert_eq!(cloze.fields, [("Text".to_string(), Side::Front), ("Back Extra".to_string(), Side::Extra)]);
    // Every graded answer is planned.
    let answers = package.reviews.len();
    assert_eq!(plan.progress.answers as usize, answers);
    assert_eq!(plan.cards.iter().map(|c| c.card.reviews.len()).sum::<usize>(), answers);
    assert!(plan.again.is_none());
    // A card is suspended when every one of its source cards is, and listed when some are.
    let mut all = 0;
    let mut some = 0;
    for note in &package.notes {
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
    // Both images are kept; the two sounds and a missing image are listed.
    assert_eq!((plan.media.images, plan.media.sounds), (2, 2));
    let not_kept = |why| {
        plan.media.not_kept.iter().filter(|(_, w)| *w == why).map(|(n, _)| n.as_str()).collect::<Vec<_>>()
    };
    assert_eq!(not_kept(plan::Why::Sound).len(), 2);
    assert_eq!(not_kept(plan::Why::Missing), ["missing-diagram.png"]);
    assert_eq!(plan.cards.iter().map(|c| c.images.len()).sum::<usize>(), 2);
    let entries = ["heart-diagram.png", "paste-cell-wall.png"]
        .map(|name| (name.to_string(), package.media[name].entry.clone()));
    assert_eq!(plan.media.entries, entries.into());
    // Answered long before the import, many prompts are due.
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
/// Everything in the file going to a new collection called `name`.
fn all_into(name: &str) -> Choices {
    let row = RowChoice { collection: Some(ImportCollection::New(name.into())), ..RowChoice::default() };
    Choices { decks: BTreeMap::from([(Vec::new(), row)]), ..Choices::default() }
}

fn imported_modern() -> (Library, Package, Package) {
    let mut lib = library();
    let modern = read("sample-modern.apkg");
    import(&mut lib, &plan::build(&modern, &HashMap::new(), all_into("Modern"), NOW));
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
    assert_eq!(again.same, 281 - 8);
    assert_eq!(again.edited_in_kata, [edited]);
    assert_eq!(again.deleted_in_kata, 0);
    // The edited card isn't written; the other seven changed cards and the 12 new ones are.
    assert!(plan.cards.iter().all(|c| c.card.matched != Some(edited)));
    assert_eq!(plan.cards.iter().filter(|c| c.card.matched.is_some() && c.card.take_fields).count(), 7);
    assert_eq!(plan.cards.iter().filter(|c| c.card.matched.is_none()).count(), 12);
    let collection = known(&lib)[&format!("anki:{}", changed[0])].collection.unwrap();
    assert_eq!(*only(&plan), ImportCollection::Existing(collection));

    let sides = |lib: &Library| {
        let c = lib.card(untouched).unwrap().unwrap();
        (c.front, c.back, c.extra)
    };
    let before = sides(&lib);
    import(&mut lib, &plan);
    assert_eq!(lib.card(edited).unwrap().unwrap().back, "my own answer");
    assert_ne!(sides(&lib), before, "the file's change came in");
    assert_eq!(live_cards(&lib), 293);
    assert!(
        lib.collections().unwrap().iter().all(|c| c.id == collection),
        "new cards join the same collection"
    );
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
    assert_eq!((again.to_read, again.edited_in_kata.as_slice()), (280, [edited].as_slice()));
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
    assert_eq!(plan.again.as_ref().unwrap().to_read, 281 - 8);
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
    assert_eq!(live_cards(&lib), 293);
    // Importing it again with Add new only changes nothing.
    let plan = plan::build(&updated, &known(&lib), Again::AddNewOnly, NOW);
    assert_eq!(plan.cards.len(), 0);
}

#[test]
fn no_card_is_ever_deleted() {
    let mut lib = library();
    let updated = read("sample-updated.apkg");
    import(&mut lib, &plan::build(&updated, &HashMap::new(), Again::Update, NOW));
    assert_eq!(live_cards(&lib), 293);
    // The older file lacks 12 of those notes; under every choice they stay.
    let modern = read("sample-modern.apkg");
    for again in [Again::Update, Again::Replace, Again::AddNewOnly] {
        let plan = plan::build(&modern, &known(&lib), again, NOW);
        import(&mut lib, &plan);
        assert_eq!(live_cards(&lib), 293);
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
    assert_eq!(*only(&plan), ImportCollection::Nowhere);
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
    assert_eq!(live_cards(&lib), 292);
}

#[test]
fn another_files_deck_of_the_same_name_stays_apart() {
    let mut lib = library();
    import(&mut lib, &plan::build(&read("sample-modern.apkg"), &HashMap::new(), Again::Update, NOW));
    let other = read_bytes(&one_note_package("other-guid", 5, 7), &Limits::DEFAULT).unwrap();
    let choices = Choices { taken: lib.loose_decks_in_use().unwrap(), ..Choices::default() };
    let plan = plan::build(&other, &known(&lib), choices, NOW);
    assert_eq!(plan.decks.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["Medicine"]);
    import(&mut lib, &plan);
    assert_eq!(lib.collections().unwrap(), []);
    let decks = lib.decks(&Day::utc(NOW)).unwrap();
    assert_eq!(decks.iter().filter(|d| d.name == "Medicine").count(), 1);
    assert_eq!(decks.iter().find(|d| d.name == "Medicine 2").map(|d| d.total), Some(1));
}

fn text_plan(name: &str, known: &HashMap<String, SourceState>) -> ImportPlan {
    let source = text::read(&std::fs::read(fixture(name)).unwrap(), name);
    let roles = text::guess_roles(&source.rows, source.header);
    plan::build_text(&source, &roles, CardKind::Basic, known, Again::Update)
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
    assert_eq!(*only(&plan), ImportCollection::Nowhere);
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
        kind: CardKind::Basic,
        path: Vec::new().into(),
        decks: Vec::new().into(),
        collection,
        version: 0,
        answers_to: 0,
        edited_since: false,
        deleted,
        tags: Vec::new(),
        asks: Vec::new(),
        held: HeldAnswers::default(),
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
    let want = [most, fewer].map(ImportCollection::Existing);
    assert_eq!(again.collections, want, "where new rows go, then where others stay");
}

#[test]
fn pasted_rows_and_notes_are_keyed_by_what_they_hold() {
    let source = text::read(b"hola,hello\n", "");
    let roles = text::guess_roles(&source.rows, source.header);
    let pasted = plan::build_text(&source, &roles, CardKind::Basic, &HashMap::new(), Again::Update);
    assert!(pasted.cards[0].card.source.is_none(), "pasted text has no name to match by");
    let notes = notes::read("hola::hello\n\nadios::goodbye\n", "words.md");
    let first = plan::build_notes(&notes, &HashMap::new(), Again::Update);
    let key = first.cards[0].card.source.as_ref().unwrap().id.clone();
    let state = SourceState {
        card: CardId::new(),
        kind: CardKind::Basic,
        path: Vec::new().into(),
        decks: Vec::new().into(),
        collection: None,
        version: 0,
        answers_to: 0,
        edited_since: false,
        deleted: false,
        tags: Vec::new(),
        asks: Vec::new(),
        held: HeldAnswers::default(),
        undone: std::collections::HashSet::new(),
    };
    let again = plan::build_notes(&notes, &HashMap::from([(key, state)]), Again::Update);
    assert_eq!((again.cards.len(), skipped(&again, SkipWhy::AlreadyHere)), (1, 1));
}

#[test]
fn the_notes_plan_reads() {
    let source =
        notes::read(&std::fs::read_to_string(fixture("obsidian-notes.md")).unwrap(), "obsidian-notes.md");
    let plan = plan::build_notes(&source, &HashMap::new(), Again::Update);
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
    let plan = plan::build_text(&source, &roles, CardKind::Basic, &HashMap::new(), Again::Update);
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
    let plan = plan::build_notes(&source, &HashMap::new(), Again::Update);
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
    plan::build_text(
        source,
        &[text::Role::Front, text::Role::Back],
        CardKind::Basic,
        &HashMap::new(),
        Again::Update,
    )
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
    let first = plan::build(&modern, &HashMap::new(), all_into("Modern"), NOW);
    import(&mut lib, &first);
    let ImportCollection::Existing(collection) =
        *only(&plan::build(&modern, &known(&lib), Again::Update, NOW))
    else {
        panic!("imported once, the file joins its collection");
    };
    lib.delete(EntityRef::Collection(collection)).unwrap();

    let again = plan::build(&modern, &known(&lib), Again::Update, NOW);
    assert_eq!(*only(&again), ImportCollection::Nowhere);
    import(&mut lib, &again);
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
        let plan = plan::build_notes(&source, &HashMap::new(), Again::Update);
        assert_eq!(plan.skipped, [(SkipWhy::EmptyFront, 1)], "{markdown:?}");
    }
}

#[test]
fn a_row_keeps_its_key_whatever_its_columns_are_taken_for() {
    let source = text::read(b"Term,Definition,Notes\nhola,hello,informal\nadios,goodbye,\n", "words.csv");
    let keys = |roles: &[text::Role]| -> Vec<String> {
        plan::build_text(&source, roles, CardKind::Basic, &HashMap::new(), Again::Update)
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
        plan::build_text(&source, roles, CardKind::Basic, &HashMap::new(), Again::Update).cards[0]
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
        plan::build_text(&source, &roles, CardKind::Basic, &HashMap::new(), Again::Update).cards[0]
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

/// A made-up package: deck names by id, then notes as (guid, type id, deck
/// id, tags, fields), each with one card per template of its type.
fn made_up(decks: &[(i64, &str)], notes: &[(&str, i64, i64, &str, &[&str])]) -> Package {
    let field = |name: &str| name.to_string();
    let note_type =
        |name: &str, fields: &[&str], cloze: bool, templates: &[(&str, &str)]| kata_import::NoteType {
            name: name.into(),
            fields: fields.iter().map(|f| field(f)).collect(),
            templates: templates.iter().map(|(q, a)| template(q, a)).collect(),
            css: String::new(),
            cloze,
        };
    let types = BTreeMap::from([
        (1, note_type("Basic", &["Front", "Back"], false, &[("{{Front}}", "{{Back}}")])),
        (2, note_type("Cloze", &["Text", "Extra"], true, &[("{{cloze:Text}}", "{{cloze:Text}}{{Extra}}")])),
        (
            3,
            note_type(
                "Graded",
                &["Question", "Answer", "Difficulty"],
                false,
                &[("{{Difficulty}} {{Question}}", "{{Difficulty}} {{Answer}}")],
            ),
        ),
    ]);
    Package {
        source: kata_import::SourceKind::Anki,
        name: "file".into(),
        decks: decks.iter().map(|(id, name)| (*id, name.split("::").map(String::from).collect())).collect(),
        types,
        notes: (1..)
            .zip(notes)
            .map(|(id, (guid, mid, _, tags, fields))| kata_import::Note {
                id,
                guid: (*guid).into(),
                mid: *mid,
                modified_s: 5,
                fields: fields.iter().map(|f| field(f)).collect(),
                tags: tags.split_whitespace().map(String::from).collect(),
            })
            .collect(),
        cards: (1..)
            .zip(notes)
            .map(|(id, (_, _, deck, _, _))| kata_import::SourceCard {
                id,
                note: id,
                deck: *deck,
                ord: 0,
                state: kata_import::SourceState::New,
                suspended: false,
            })
            .collect(),
        reviews: (1..)
            .zip(notes)
            .map(|(card, _)| kata_import::SourceReview {
                card,
                at_ms: NOW - 1_000 - card,
                grade: 3,
                duration_ms: 1,
                kind: 1,
            })
            .collect(),
        media: BTreeMap::new(),
        skipped: Vec::new(),
    }
}

fn spanish() -> Package {
    made_up(
        &[(1, "Spanish"), (2, "Spanish::Verbs"), (3, "Rust")],
        &[
            ("hola", 1, 1, "greeting", &["hola", "hello"]),
            ("ser", 1, 2, "verb hard", &["ser", "to be"]),
            ("ir", 2, 2, "verb", &["{{c1::ir}} is to go", "irregular"]),
            ("own", 3, 3, "", &["What is `own`?", "**One** owner", "Very hard"]),
        ],
    )
}

fn path(p: &str) -> Vec<String> {
    p.split('/').filter(|s| !s.is_empty()).map(String::from).collect()
}

fn choose(rows: &[(&str, RowChoice)]) -> Choices {
    Choices { decks: rows.iter().map(|(p, row)| (path(p), row.clone())).collect(), ..Choices::default() }
}

fn tags(list: &[(&str, TagChoice)]) -> RowChoice {
    let tags = list.iter().map(|(t, c)| ((*t).to_string(), *c)).collect();
    RowChoice { tags, ..RowChoice::default() }
}

fn planned<'p>(plan: &'p ImportPlan, guid: &str) -> &'p kata_import::plan::PlannedCard {
    let id = format!("anki:{guid}");
    plan.cards.iter().find(|c| c.card.source.as_ref().is_some_and(|s| s.id == id)).expect("planned")
}

fn row<'r>(rows: &'r [DeckRow], at: &str) -> &'r DeckRow {
    rows.iter().find(|r| r.path == path(at)).expect("a row")
}

fn plan_with(choices: &Choices) -> (ImportPlan, Vec<DeckRow>) {
    let plan = plan::build(&spanish(), &HashMap::new(), choices.clone(), NOW);
    let rows = plan.table.rows(choices, &plan.collections);
    (plan, rows)
}

#[test]
fn a_row_for_everything_and_each_deck_adds_up() {
    let (plan, rows) = plan_with(&Choices::default());
    let shown: Vec<(String, u32, u32, u32, Tick)> =
        rows.iter().map(|r| (r.path.join("/"), r.total, r.cards, r.own, r.tick)).collect();
    let want = [
        (String::new(), 4, 4, 0, Tick::On),
        ("Rust".into(), 1, 1, 1, Tick::On),
        ("Spanish".into(), 3, 3, 1, Tick::On),
        ("Spanish/Verbs".into(), 2, 2, 2, Tick::On),
    ];
    assert_eq!(shown, want);
    assert_eq!(plan.collections, [ImportCollection::Nowhere]);
    let all = row(&rows, "");
    assert_eq!((all.collection.value, all.kind.value), (Some(0), None), "one place, mixed kinds");
    assert_eq!(row(&rows, "Rust").kind.value, Some(CardKind::Basic));
    let names: Vec<&str> = row(&rows, "Spanish").tags.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["verb", "greeting", "hard"], "most used first");
    let types = ["", "Spanish", "Spanish/Verbs", "Rust"]
        .map(|at| row(&rows, at).types.iter().map(|t| t.id.as_str()).collect::<Vec<_>>().join(" "));
    assert_eq!(types, ["1 2 3", "1 2", "1 2", "3"], "the source types of the cards inside");
}

#[test]
fn a_deck_and_a_card_can_each_differ_from_the_row_above() {
    let kind = |kind| RowChoice { kind: Some(kind), ..RowChoice::default() };
    let mut choices = choose(&[("", kind(CardKind::Typed)), ("Spanish/Verbs", kind(CardKind::Reversed))]);
    choices.cards.insert("anki:ser".into(), kind(CardKind::Basic));
    let (plan, rows) = plan_with(&choices);
    let kinds = ["hola", "ser", "ir", "own"].map(|g| planned(&plan, g).card.new.kind);
    assert_eq!(kinds, [CardKind::Typed, CardKind::Basic, CardKind::Reversed, CardKind::Typed]);
    let cell = |at| {
        let cell = &row(&rows, at).kind;
        (cell.value, cell.set, cell.differ)
    };
    assert_eq!(cell(""), (Some(CardKind::Typed), true, 2));
    assert_eq!(cell("Spanish"), (Some(CardKind::Typed), false, 2));
    assert_eq!(cell("Spanish/Verbs"), (Some(CardKind::Reversed), true, 1));
    assert_eq!(cell("Rust"), (Some(CardKind::Typed), false, 0));
}

#[test]
fn a_tag_is_added_or_left_out_by_the_nearest_row() {
    use TagChoice::{Add, Keep, Out};
    let mut choices = choose(&[
        ("", tags(&[("mine", Add)])),
        ("Spanish", tags(&[("verb", Out), ("mine", Out)])),
        ("Spanish/Verbs", tags(&[("mine", Keep)])),
    ]);
    choices.cards.insert("anki:ir".into(), tags(&[("verb", Keep), ("go", Add)]));
    let (plan, rows) = plan_with(&choices);
    let of = |guid| planned(&plan, guid).card.new.tags.clone();
    assert_eq!(of("hola"), ["greeting"]);
    assert_eq!(of("ser"), ["hard", "mine"]);
    assert_eq!(of("ir"), ["verb", "go", "mine"]);
    assert_eq!(of("own"), ["Very-hard", "mine"]);
    let all = &row(&rows, "").tags[0];
    assert_eq!((all.name.as_str(), all.added, all.tick), ("mine", Some(Added::Here), Tick::Some));
    let menu = plan.table.tags(&choices, &path("Spanish"));
    let verb = menu.iter().find(|t| t.name == "verb").unwrap();
    assert_eq!((verb.cards, verb.tick), (2, Tick::Some), "left out on the deck, kept by one card");
    let verbs = path("Spanish/Verbs");
    let card = plan.table.card_tags(&choices, &verbs, plan.table.card(&verbs, "anki:ir").unwrap());
    let added: Vec<_> = card.iter().map(|t| (t.name.as_str(), t.added)).collect();
    assert_eq!(added, [("go", Some(Added::Here)), ("mine", Some(Added::Above)), ("verb", None)]);
}

#[test]
fn an_unticked_deck_stays_out_and_a_card_inside_can_still_come() {
    let include = |on| RowChoice { include: Some(on), ..RowChoice::default() };
    let mut choices = choose(&[("Spanish", include(false))]);
    choices.cards.insert("anki:ser".into(), include(true));
    let (plan, rows) = plan_with(&choices);
    assert_eq!(plan.cards.len(), 2);
    let ticks =
        ["", "Spanish", "Spanish/Verbs", "Rust"].map(|at| (row(&rows, at).cards, row(&rows, at).tick));
    assert_eq!(ticks, [(2, Tick::Some), (1, Tick::Some), (1, Tick::Some), (1, Tick::On)]);
    assert_eq!(plan.progress.answers, 2, "only their answers come");
}

#[test]
fn a_chosen_text_and_fields_are_read_so() {
    let text = |t| RowChoice { text: Some(t), ..RowChoice::default() };
    let mut choices = choose(&[("Rust", text(TextAs::Markdown))]);
    choices.fields.insert("3".into(), vec![Side::Back, Side::Front, Side::Extra]);
    let (plan, rows) = plan_with(&choices);
    let new = &planned(&plan, "own").card.new;
    assert_eq!((new.front.as_str(), new.back.as_str()), ("**One** owner", "What is `own`?"));
    assert_eq!((new.extra.as_str(), new.tags.len()), ("Very hard", 0));
    let cell = row(&rows, "Rust").text.clone().unwrap();
    assert_eq!((cell.value, cell.set), (Some(TextAs::Markdown), true));
    let graded = plan.types.iter().find(|t| t.id == "3").unwrap();
    assert_eq!(graded.fields[2], ("Difficulty".into(), Side::Extra));
    // Left alone, Difficulty is a tag, not part of the question.
    let (plan, _) = plan_with(&choose(&[("Rust", text(TextAs::Plain))]));
    let new = &planned(&plan, "own").card.new;
    assert_eq!((new.front.as_str(), new.back.as_str()), ("What is \\`own\\`?", "\\*\\*One\\*\\* owner"));
    assert_eq!(new.tags, ["Very-hard"]);
}

#[test]
fn each_top_deck_can_have_its_own_collection() {
    let into = |name: &str| RowChoice {
        collection: Some(ImportCollection::New(name.into())),
        ..RowChoice::default()
    };
    let choices = choose(&[("Spanish", into("Spanish")), ("Rust", into("Rust"))]);
    let (plan, rows) = plan_with(&choices);
    let mut lib = library();
    import(&mut lib, &plan);
    let decks = lib.decks(&Day::utc(NOW)).unwrap();
    let collections = lib.collections().unwrap();
    let of = |deck: &str| {
        let deck = decks.iter().find(|d| d.name == deck).unwrap();
        collections.iter().find(|c| Some(c.id) == deck.collection).map(|c| c.name.clone())
    };
    assert_eq!(of("Rust").as_deref(), Some("Rust"));
    assert_eq!(of("Spanish").as_deref(), Some("Spanish"));
    assert_eq!(collections.len(), 2, "none made for the file itself: {collections:?}");
    assert_eq!(row(&rows, "").collection, plan::Cell { value: None, set: false, differ: 0 });

    // The file again, with a new note in a deck: it joins the others there.
    let mut newer = spanish();
    newer.notes.push(kata_import::Note { id: 9, guid: "estar".into(), ..newer.notes[1].clone() });
    newer.cards.push(kata_import::SourceCard { id: 9, note: 9, ..newer.cards[1] });
    let again = plan::build(&newer, &known(&lib), Again::Update, NOW);
    import(&mut lib, &again);
    assert_eq!(lib.collections().unwrap().len(), 2);
    let verbs = lib.decks(&Day::utc(NOW)).unwrap().into_iter().filter(|d| d.name == "Verbs");
    assert_eq!(verbs.map(|d| d.total).collect::<Vec<_>>(), [3]);
}

#[test]
fn cards_deleted_here_come_back_only_when_asked() {
    let mut lib = library();
    import(&mut lib, &plan::build(&spanish(), &HashMap::new(), Again::Update, NOW));
    lib.delete_cards(&[card_from(&lib, "ser")]).unwrap();
    let left = plan::build(&spanish(), &known(&lib), Again::Update, NOW);
    assert_eq!((left.cards.len(), left.again.unwrap().deleted_in_kata), (0, 1));
    let choices = Choices { restore: true, ..Choices::default() };
    let back = plan::build(&spanish(), &known(&lib), choices, NOW);
    assert_eq!((back.cards.len(), back.again.as_ref().unwrap().deleted_in_kata), (1, 1));
    assert_eq!(planned(&back, "ser").card.reviews.len(), 1, "with its answers");
    import(&mut lib, &back);
    assert_eq!(live_cards(&lib), 4);
}

#[test]
fn a_preview_is_the_card_the_import_writes() {
    let kind = RowChoice { kind: Some(CardKind::Reversed), ..tags(&[("mine", TagChoice::Add)]) };
    let choices = choose(&[("Spanish", kind)]);
    let (plan, _) = plan_with(&choices);
    let package = spanish();
    let index = plan::Index::new(&package);
    for (at, guid) in ["hola", "ser", "ir", "own"].into_iter().enumerate() {
        let shown = plan::preview(&package, &index, &choices, at).unwrap();
        assert_eq!(shown.new, planned(&plan, guid).card.new, "{guid}");
    }
}

#[test]
fn rows_of_text_take_the_same_choices() {
    let source = rows(&[["uno", "one"], ["**dos**", "two"], ["{{c1::tres}}", "three"]]);
    let roles = [text::Role::Front, text::Role::Back];
    let build = |choices: &Choices| {
        plan::build_text(&source, &roles, CardKind::Basic, &HashMap::new(), choices.clone())
    };
    let first = build(&Choices::default());
    let deck = first.table.rows(&Choices::default(), &first.collections)[1].path.clone();
    let key = first.table.cards(&deck)[0].key.clone();
    let mut choices = Choices::default();
    choices.decks.insert(
        deck,
        RowChoice {
            text: Some(TextAs::Markdown),
            kind: Some(CardKind::Typed),
            ..tags(&[("numbers", TagChoice::Add)])
        },
    );
    choices.cards.insert(key, RowChoice { include: Some(false), ..RowChoice::default() });
    let plan = build(&choices);
    let made: Vec<_> = plan.cards.iter().map(|c| c.card.new.clone()).collect();
    assert_eq!(made.len(), 2, "the first is left out");
    assert_eq!((made[0].front.as_str(), made[0].kind), ("**dos**", CardKind::Typed));
    assert_eq!(
        (made[1].front.as_str(), made[1].back.as_str(), made[1].extra.as_str()),
        ("[…]", "tres", "three")
    );
    assert!(made.iter().all(|c| c.tags == ["numbers"]));
    let made_key = &plan.cards[0].card.source.as_ref().unwrap().id;
    let shown = plan::preview_text(&source, &roles, CardKind::Basic, &choices, 1, made_key).unwrap();
    assert_eq!(shown.new, made[0]);
}

#[test]
fn an_edit_made_after_the_plan_is_kept_and_each_part_that_differs_is_read() {
    let (mut lib, modern, _) = imported_modern();
    let right = contents(&lib);
    let card = card_from(&lib, &modern.notes[0].guid);
    let id = format!("anki:{}", modern.notes[0].guid);
    // Whichever part an older Kata read badly, reading again mends it.
    for change in 0..4 {
        let mut badly = plan::build(&modern, &known(&lib), Again::ReadAgain, NOW);
        let new = &mut badly.cards.iter_mut().find(|c| c.card.matched == Some(card)).unwrap().card.new;
        match change {
            0 => new.front.push_str(" badly"),
            1 => new.extra.push_str(" badly"),
            2 => new.tags.push("badly".into()),
            _ => new.kind = if new.kind == CardKind::Typed { CardKind::Basic } else { CardKind::Typed },
        }
        import(&mut lib, &badly);
        assert_ne!(contents(&lib)[&id], right[&id], "{change}");
        let mended = plan::build(&modern, &known(&lib), Again::ReadAgain, NOW);
        import(&mut lib, &mended);
        assert_eq!(contents(&lib)[&id], right[&id], "{change}");
    }
    let plan = plan::build(&modern, &known(&lib), Again::ReadAgain, NOW);
    lib.edit_card(card, vec![CardField::Back("my own answer".into())]).unwrap();
    import(&mut lib, &plan);
    assert_eq!(lib.card(card).unwrap().unwrap().back, "my own answer");
}

#[test]
fn a_row_that_cant_come_in_given_twice_has_one_row_in_the_table() {
    let plan = plan_rows(&rows(&[["uno", ""], ["uno", ""], ["dos", "two"]]));
    let shown = plan.table.rows(&Choices::default(), &plan.collections);
    let keys: Vec<&str> = plan.table.cards(&shown[1].path).iter().map(|c| c.key.as_str()).collect();
    assert_eq!(keys.len(), 2, "{keys:?}");
    assert_ne!(keys[0], keys[1]);
    assert_eq!((skipped(&plan, SkipWhy::EmptyBack), skipped(&plan, SkipWhy::Repeat)), (1, 1));
}

/// The made-up package imported into collection "First", with its rows as
/// planned again with `choices`.
fn again_with(choices: &Choices, change: impl FnOnce(&mut Package)) -> (Library, ImportPlan, Vec<DeckRow>) {
    let mut lib = library();
    let mut package = spanish();
    import(&mut lib, &plan::build(&package, &HashMap::new(), all_into("First"), NOW));
    change(&mut package);
    let plan = plan::build(&package, &known(&lib), choices.clone(), NOW);
    let rows = plan.table.rows(choices, &plan.collections);
    (lib, plan, rows)
}

#[test]
fn a_choice_shows_only_on_cards_it_reaches() {
    let all = RowChoice {
        kind: Some(CardKind::Typed),
        text: Some(TextAs::Plain),
        collection: Some(ImportCollection::New("Else".into())),
        ..tags(&[("mine", TagChoice::Add), ("verb", TagChoice::Out)])
    };
    let choices = choose(&[("", all)]);
    // "ser" is changed in the file, and "estar" is new to it.
    let (lib, plan, rows) = again_with(&choices, |package| {
        package.notes[1].modified_s = 9;
        package.notes.push(kata_import::Note { id: 9, guid: "estar".into(), ..package.notes[1].clone() });
        package.cards.push(kata_import::SourceCard { id: 9, note: 9, ..package.cards[1] });
    });
    let name = |at: &str| match row(&rows, at).collection.value.map(|c| &plan.collections[c]) {
        Some(ImportCollection::New(name)) => name.clone(),
        Some(ImportCollection::Existing(id)) => {
            lib.collections().unwrap().into_iter().find(|c| c.id == *id).unwrap().name
        }
        other => format!("{other:?}"),
    };
    assert_eq!((name("Spanish/Verbs"), row(&rows, "Spanish/Verbs").fresh), ("Else".into(), 1));
    assert_eq!((name("Rust"), row(&rows, "Rust").fresh), ("First".into(), 0), "its cards stay there");
    let kinds = ["Spanish/Verbs", "Rust"].map(|at| (row(&rows, at).kind.value, row(&rows, at).takes));
    assert_eq!(kinds, [(Some(CardKind::Typed), 2), (Some(CardKind::Basic), 0)]);
    let text = ["Spanish/Verbs", "Rust"].map(|at| row(&rows, at).text.as_ref().and_then(|t| t.value));
    assert_eq!(text, [Some(TextAs::Plain), None], "how one here was read isn't kept");
    let names = |at: &str| -> Vec<String> { row(&rows, at).tags.iter().map(|t| t.name.clone()).collect() };
    assert_eq!(names("Spanish/Verbs"), ["mine", "hard"]);
    assert_eq!(names("Rust"), ["Very-hard"]);
    let verbs = path("Spanish/Verbs");
    let of = |guid: &str| {
        let card = plan.table.card(&verbs, &format!("anki:{guid}")).unwrap();
        let tags = plan.table.card_tags(&choices, &verbs, card);
        let tags: Vec<_> = tags.into_iter().map(|t| (t.name, t.tick == Tick::On, t.added)).collect();
        (card.takes, card.kind, tags)
    };
    assert_eq!(of("ir"), (false, CardKind::Cloze, vec![("verb".into(), true, None)]), "stays as it is");
    let ser = vec![
        ("mine".into(), true, Some(Added::Above)),
        ("hard".into(), true, None),
        ("verb".into(), false, None),
    ];
    assert_eq!(of("ser"), (true, CardKind::Typed, ser));
}

#[test]
fn each_way_in_counts_the_cards_it_writes() {
    let count = |again: Again| {
        let mut lib = library();
        let mut package = spanish();
        import(&mut lib, &plan::build(&package, &HashMap::new(), Again::Update, NOW));
        lib.edit_card(card_from(&lib, "hola"), vec![CardField::Back("mine".into())]).unwrap();
        lib.edit_card(card_from(&lib, "ser"), vec![CardField::Back("mine".into())]).unwrap();
        package.notes[1].modified_s = 9;
        package.notes[2].modified_s = 9;
        let plan = plan::build(&package, &known(&lib), again, NOW);
        let counts = plan.again.clone().unwrap();
        (plan.cards.len(), counts.to_update, counts.to_replace, counts.to_read)
    };
    // "hola" and "ser" edited here, "ser" and "ir" changed in the file.
    assert_eq!(count(Again::Update), (1, 1, 3, 2));
    assert_eq!(count(Again::Replace), (3, 1, 3, 2));
    assert_eq!(count(Again::ReadAgain), (2, 1, 3, 2));
}

#[test]
fn a_kind_no_card_inside_can_take_isnt_shown_as_taken() {
    let kind = |kind| RowChoice { kind: Some(kind), ..RowChoice::default() };
    let (_, rows) = plan_with(&choose(&[("", kind(CardKind::Cloze))]));
    let shown = |at| (row(&rows, at).kind.value, row(&rows, at).kind.set);
    assert_eq!(shown("Rust"), (Some(CardKind::Basic), false));
    assert_eq!(shown(""), (Some(CardKind::Cloze), true), "one card takes it");
}

#[test]
fn a_card_left_out_shows_the_kind_it_would_be() {
    let package = made_up(
        &[(1, "A")],
        &[
            ("lone", 1, 1, "", &["uno", ""]),
            ("pair", 1, 1, "", &["dos", "two"]),
            ("emptied", 1, 1, "", &["tres", "<div>&nbsp;<br></div>"]),
            ("heard", 1, 1, "", &["cuatro", "[sound:cuatro.mp3]"]),
        ],
    );
    let kinds = |include: bool| -> Vec<CardKind> {
        let row =
            RowChoice { kind: Some(CardKind::Reversed), include: Some(include), ..RowChoice::default() };
        let plan = plan::build(&package, &HashMap::new(), choose(&[("A", row)]), NOW);
        plan.table.cards(&path("A")).iter().map(|c| c.kind).collect()
    };
    assert_eq!(kinds(true), [CardKind::Basic, CardKind::Reversed, CardKind::Basic, CardKind::Basic]);
    assert_eq!(kinds(false), kinds(true));
}

#[test]
fn a_chosen_card_is_found_wherever_the_file_has_it_now() {
    let mut choices = Choices::default();
    for key in ["anki:ser", "anki:gone"] {
        choices.cards.insert(key.into(), RowChoice { include: Some(false), ..RowChoice::default() });
    }
    let (plan, _) = plan_with(&choices);
    let chosen: Vec<_> = plan
        .table
        .chosen_cards(&choices)
        .into_iter()
        .map(|(card, path)| (card.key.clone(), path.to_vec()))
        .collect();
    assert_eq!(chosen, [("anki:ser".to_string(), path("Spanish/Verbs"))]);
}

#[test]
fn rows_that_differ_only_in_their_tags_are_told_apart_once_those_are_a_side() {
    let source = text::read(b"front,back,tags\nrun,go fast,verb\nrun,go fast,noun\n", "words.csv");
    let roles = [text::Role::Front, text::Role::Back, text::Role::Back];
    let plan_of = |known: &HashMap<String, SourceState>, choices: &Choices| {
        plan::build_text(&source, &roles, CardKind::Basic, known, choices.clone())
    };
    let plan = plan_of(&HashMap::new(), &Choices::default());
    let deck = path("words");
    let cards = plan.table.cards(&deck).to_vec();
    assert_eq!((cards.len(), plan.cards.len()), (2, 2));
    assert_ne!(cards[0].key, cards[1].key);
    // Each is chosen for, and looked at, by itself.
    let mut choices = Choices::default();
    choices
        .cards
        .insert(cards[1].key.clone(), RowChoice { kind: Some(CardKind::Typed), ..RowChoice::default() });
    let look = |at: usize| {
        plan::preview_text(&source, &roles, CardKind::Basic, &choices, cards[at].note, &cards[at].key)
            .unwrap()
            .new
    };
    assert_eq!((look(0).kind, look(1).kind), (CardKind::Basic, CardKind::Typed));
    assert!(look(1).back.contains("noun"));
    // Both are known when the file comes again.
    let mut lib = library();
    import(&mut lib, &plan);
    let known = lib.sources(&plan::row_prefix(&source.name).unwrap()).unwrap();
    let again = plan_of(&known, &Choices::default());
    assert_eq!((known.len(), again.cards.len(), skipped(&again, SkipWhy::AlreadyHere)), (2, 0, 2));
}

#[test]
fn a_repeated_row_stays_one_whatever_the_first_is_told() {
    let source = text::read(b"front,back\n**a**,b\n**a**,b\n", "words.csv");
    let roles = [text::Role::Front, text::Role::Back];
    let plan_of = |choices: &Choices| {
        plan::build_text(&source, &roles, CardKind::Basic, &HashMap::new(), choices.clone())
    };
    let key = plan_of(&Choices::default()).table.cards(&path("words"))[0].key.clone();
    for row in [
        RowChoice { text: Some(TextAs::Markdown), ..RowChoice::default() },
        RowChoice { kind: Some(CardKind::Typed), ..RowChoice::default() },
        RowChoice { include: Some(false), ..RowChoice::default() },
    ] {
        let mut choices = Choices::default();
        let brings = usize::from(row.include.is_none());
        choices.cards.insert(key.clone(), row);
        let plan = plan_of(&choices);
        assert_eq!((plan.cards.len(), skipped(&plan, SkipWhy::Repeat)), (brings, 1));
    }
}

#[test]
fn a_deck_whose_cards_here_are_in_no_collection_says_so() {
    let mut lib = library();
    import(&mut lib, &plan::build(&spanish(), &HashMap::new(), Again::Update, NOW));
    let card = card_from(&lib, "own");
    let deck = lib.card(card).unwrap().unwrap().deck;
    lib.move_deck(deck, None, None).unwrap();
    let choices = Choices::default();
    let plan = plan::build(&spanish(), &known(&lib), choices.clone(), NOW);
    let rows = plan.table.rows(&choices, &plan.collections);
    let rust = row(&rows, "Rust");
    assert_eq!((rust.fresh, rust.collection.value), (0, Some(0)));
    assert_eq!(*only(&plan), ImportCollection::Nowhere);
}

#[test]
fn a_card_here_that_cant_be_made_any_more_is_neither_new_nor_written() {
    for again in [Again::Update, Again::Replace, Again::ReadAgain] {
        let (_, plan, rows) = again_with(&again.into(), |package| {
            package.notes[1].modified_s = 9;
            package.notes[1].fields[0] = String::new();
        });
        let counts = plan.again.clone().unwrap();
        let written = match again {
            Again::Update => counts.to_update,
            Again::Replace => counts.to_replace,
            _ => counts.to_read,
        };
        assert_eq!(written as usize, plan.cards.len(), "{again:?}");
        assert_eq!(row(&rows, "Spanish/Verbs").fresh, 0, "{again:?}");
        assert_eq!(skipped(&plan, SkipWhy::EmptyFront), 1);
    }
}

#[test]
fn a_card_that_stays_shows_the_tags_it_has_here() {
    let all = RowChoice {
        text: Some(TextAs::Markdown),
        ..tags(&[("exam", TagChoice::Add), ("verb", TagChoice::Out)])
    };
    let choices = choose(&[("", all)]);
    let mut lib = library();
    import(&mut lib, &plan::build(&spanish(), &HashMap::new(), choices.clone(), NOW));
    let plan = plan::build(&spanish(), &known(&lib), choices.clone(), NOW);
    let rows = plan.table.rows(&choices, &plan.collections);
    let verbs = row(&rows, "Spanish/Verbs");
    let names: Vec<&str> = verbs.tags.iter().map(|t| t.name.as_str()).collect();
    assert!(names.contains(&"exam") && !names.contains(&"verb"), "{names:?}");
    // How its text was read isn't kept, so nothing is claimed.
    assert!(verbs.text.is_none() && plan.table.cards(&verbs.path).iter().all(|c| c.text.is_none()));
}

#[test]
fn a_deck_whose_cards_were_all_deleted_here_shows_where_it_would_go() {
    let mut lib = library();
    import(&mut lib, &plan::build(&spanish(), &HashMap::new(), Again::Update, NOW));
    lib.delete_cards(&[card_from(&lib, "own")]).unwrap();
    let choices = Choices::default();
    let plan = plan::build(&spanish(), &known(&lib), choices.clone(), NOW);
    let rows = plan.table.rows(&choices, &plan.collections);
    let rust = row(&rows, "Rust");
    assert_eq!((rust.fresh, rust.collection.value), (0, row(&rows, "Spanish").collection.value));
    assert!(rust.collection.value.is_some());
}

#[test]
fn a_note_with_more_fields_than_its_type_still_plans() {
    let mut package =
        two_card_note("Basic", &["Front", "Back"], vec![template("{{Front}}", "{{Back}}")], &["chat", "cat"]);
    package.notes[0].fields.push("left over".into());
    let plan = plan::build(&package, &HashMap::new(), Again::Update, NOW);
    let new = &plan.cards[0].card.new;
    assert_eq!((new.front.as_str(), new.back.as_str()), ("chat", "cat"));
}

#[test]
fn an_edited_card_the_file_cannot_make_is_not_said_to_be_replaced() {
    let note = |front: &str, modified: i64| {
        package_of(&format!(
            "INSERT INTO notes VALUES (1, 'g1', 7, {modified}, '', '{front}' || char(31) || 'cat');
             INSERT INTO cards VALUES (10, 1, 1, 0, 0, 0);"
        ))
    };
    let mut lib = library();
    import(&mut lib, &plan::build(&note("chat", 5), &HashMap::new(), Again::Update, NOW));
    let card = card_from(&lib, "g1");
    lib.edit_card(card, vec![CardField::Back("my own answer".into())]).unwrap();
    let listed = |front: &str| {
        let plan = plan::build(&note(front, 6), &known(&lib), Again::Replace, NOW);
        plan.again.unwrap().edited_in_kata
    };
    assert_eq!(listed("chaton"), [card]);
    assert_eq!(listed(""), [], "it stays as it is");
}

#[test]
fn a_cloze_note_with_no_cloze_left_out_shows_the_kind_it_would_be() {
    let package = package_of(
        "INSERT INTO notes VALUES (1, 'g1', 9, 5, '', 'no gap' || char(31) || '');
         INSERT INTO cards VALUES (10, 1, 1, 0, 0, 0);
         INSERT INTO notes VALUES (2, 'g2', 9, 5, '', 'a {{c1::gap}}' || char(31) || '');
         INSERT INTO cards VALUES (20, 2, 1, 0, 0, 0);",
    );
    let kinds = |include: bool| {
        let row =
            RowChoice { kind: Some(CardKind::Reversed), include: Some(include), ..RowChoice::default() };
        let choices = plan::Choices { decks: [(Vec::new(), row)].into(), ..plan::Choices::default() };
        let plan = plan::build(&package, &HashMap::new(), choices, NOW);
        let cards: Vec<CardKind> = plan.table.cards(&["Words".to_string()]).iter().map(|c| c.kind).collect();
        cards
    };
    assert_eq!(kinds(true), [CardKind::Basic, CardKind::Reversed]);
    assert_eq!(kinds(false), kinds(true));
}

#[test]
fn rows_that_differ_only_in_their_tags_are_one_card_wherever_they_are() {
    let source = |tags: &[&str]| text::TextSource {
        source: "Spreadsheet",
        name: "made-up".into(),
        rows: [vec!["Front".into(), "Back".into(), "Tags".into()]]
            .into_iter()
            .chain(tags.iter().map(|t| vec!["chat".into(), "cat".into(), (*t).into()]))
            .collect(),
        separator: Some(text::Separator::Comma),
        header: true,
        html: None,
    };
    let plan_of = |tags: &[&str], known: &HashMap<String, SourceState>| {
        let source = source(tags);
        let roles = text::guess_roles(&source.rows, source.header);
        plan::build_text(&source, &roles, CardKind::Basic, known, Again::Update)
    };
    let mut lib = library();
    import(&mut lib, &plan_of(&["animals"], &HashMap::new()));
    let prefix = plan::row_prefix("made-up").unwrap();
    let again = plan_of(&["pets", "animals"], &lib.sources(&prefix).unwrap());
    assert_eq!(again.cards.len(), 0);
}

/// Each live deck, as the collection it is in and its name.
fn placed(lib: &Library) -> BTreeSet<(Option<String>, String)> {
    let collections = lib.collections().unwrap();
    let named = |id: CollectionId| collections.iter().find(|c| c.id == id).map(|c| c.name.clone());
    lib.decks(&Day::utc(NOW)).unwrap().into_iter().map(|d| (d.collection.and_then(named), d.name)).collect()
}

#[test]
fn cards_brought_back_go_where_the_table_says() {
    let mut lib = library();
    import(&mut lib, &plan::build(&spanish(), &HashMap::new(), all_into("First"), NOW));
    let first = lib.collections().unwrap()[0].id;
    for deck in lib.decks(&Day::utc(NOW)).unwrap().iter().filter(|d| d.parent.is_none()) {
        lib.delete_tree(deck.id).unwrap();
    }
    lib.delete(EntityRef::Collection(first)).unwrap();
    let into = |name: &str| RowChoice {
        collection: Some(ImportCollection::New(name.into())),
        ..RowChoice::default()
    };
    let choices =
        Choices { restore: true, ..choose(&[("Spanish", into("Languages")), ("Rust", into("Code"))]) };
    let back = plan::build(&spanish(), &known(&lib), choices, NOW);
    import(&mut lib, &back);
    let found = placed(&lib);
    assert_eq!(live_cards(&lib), 4);
    assert!(found.iter().any(|(c, d)| c.as_deref() == Some("Languages") && d == "Spanish"), "{found:?}");
    assert!(found.iter().any(|(c, d)| c.as_deref() == Some("Code") && d == "Rust"), "{found:?}");
    assert!(found.iter().all(|(c, _)| c.is_some()), "{found:?}");
}

#[test]
fn an_import_rewound_can_come_in_again_elsewhere() {
    const HOUR_MS: i64 = 3_600_000;
    let clock = ManualClock::new(NOW);
    let mut lib = Library::open_in_memory(Box::new(clock.clone())).unwrap();
    let mine = lib.create_collection("Mine").unwrap();
    lib.create_deck("Test", Some(mine)).unwrap();
    let before = placed(&lib);
    let point = lib.rewind_points().unwrap()[0].key.clone();
    clock.set(NOW + 2 * HOUR_MS);
    import(&mut lib, &plan::build(&spanish(), &HashMap::new(), Again::Update, NOW + 2 * HOUR_MS));
    let answers = spanish_answers(&lib);
    assert!(answers > 0);
    clock.set(NOW + 3 * HOUR_MS);
    lib.rewind(&point, &|_, _| {}).unwrap();
    assert_eq!((live_cards(&lib), placed(&lib)), (0, before));
    clock.set(NOW + 4 * HOUR_MS);
    let into = |name: &str| RowChoice {
        collection: Some(ImportCollection::New(name.into())),
        ..RowChoice::default()
    };
    let choices =
        Choices { restore: true, ..choose(&[("Spanish", into("Languages")), ("Rust", into("Code"))]) };
    let back = plan::build(&spanish(), &known(&lib), choices, NOW + 4 * HOUR_MS);
    import(&mut lib, &back);
    let names: BTreeSet<_> = placed(&lib).into_iter().filter_map(|(c, _)| c).collect();
    assert_eq!(names, ["Code", "Languages", "Mine"].map(String::from).into());
    assert_eq!((live_cards(&lib), spanish_answers(&lib)), (4, answers));
}

/// The answers live cards from [`spanish`] hold, each counted as often as it is there.
fn spanish_answers(lib: &Library) -> u32 {
    known(lib)
        .values()
        .filter(|state| !state.deleted)
        .flat_map(|state| lib.card(state.card).unwrap().unwrap().prompts)
        .map(|(_, schedule)| schedule.reps)
        .sum()
}
