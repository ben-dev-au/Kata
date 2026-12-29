// SPDX-License-Identifier: AGPL-3.0-or-later
//! Rewind (decision 71): the library put back as it was at a point, by new
//! changes, compared row by row with a copy of the file taken at the point.

mod common;

use std::cell::Cell as Counter;
use std::path::{Path, PathBuf};

use common::{HOUR_MS, T0, UNDO_V12, UNDO_V13, UNDO_V14, card, exchange};
use kata_core::clock::ManualClock;
use kata_core::day::Day;
use kata_core::event::{CardField, DeckField, DraftNote, EntityRef, Suggestion};
use kata_core::ids::{CardId, DeckId, EventId, PromptKey, PromptRef};
use kata_core::model::{CardKind, Grade, StudyMode};
use kata_core::settings::Setting;
use kata_core::store::{ImportBatch, ImportCard, ImportCollection, ImportReview, Library, RewindPoint};
use rusqlite::{Connection, params};

const DAY_MS: i64 = 24 * HOUR_MS;
/// The first hour's start after `T0`.
const H0: i64 = (T0 / HOUR_MS + 1) * HOUR_MS;
const GRADES: [Grade; 4] = [Grade::Again, Grade::Hard, Grade::Good, Grade::Easy];

/// A library kept in its own folder, so it can be copied and has a media folder.
struct Kept {
    lib: Library,
    clock: ManualClock,
    path: PathBuf,
    dir: tempfile::TempDir,
}

fn open() -> Kept {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let clock = ManualClock::new(T0);
    let lib = Library::open(&path, Box::new(clock.clone())).unwrap();
    Kept { lib, clock, path, dir }
}

impl Kept {
    /// A copy of the file as it stands, named `name`.
    fn copy(&self, name: &str) -> PathBuf {
        let to = self.dir.path().join(name);
        let conn = Connection::open(&self.path).unwrap();
        conn.execute("VACUUM INTO ?1", params![to.to_str().unwrap()]).unwrap();
        to
    }

    /// The point just after the latest change.
    fn now_point(&self) -> String {
        self.lib.rewind_points().unwrap()[0].key.clone()
    }

    fn rewind(&mut self, point: &str) -> kata_core::store::RewindReport {
        self.lib.rewind(point, &|_, _| {}).unwrap()
    }

    fn at(&self, ms: i64) {
        self.clock.set(ms);
    }

    fn answer(&mut self, card: CardId, grade: Grade) -> EventId {
        let key = self.lib.card(card).unwrap().unwrap().prompts[0].0;
        self.lib.review(PromptRef { card, key }, grade, StudyMode::Flip, 3_000).unwrap().review
    }
}

/// The rows that tell the library apart from the copy at `copy`, by what.
fn differences(library: &Path, copy: &Path) -> Vec<(&'static str, i64)> {
    let conn = Connection::open(library).unwrap();
    conn.execute("ATTACH DATABASE ?1 AS o", params![copy.to_str().unwrap()]).unwrap();
    let checks: [(&str, &str); 6] = [
        ("collections", "SELECT id, name, archived FROM {s}collections WHERE live = 1"),
        (
            "decks",
            "SELECT d.id, d.name, d.collection, d.code_language, d.assessments, d.nice, d.parent, d.archived, \
             d.tree_parent, d.tree_collection, d.hidden FROM {s}decks d \
             WHERE (d.live = 1 OR EXISTS (SELECT 1 FROM {s}cards c WHERE c.deck = d.id AND c.live = 1))",
        ),
        (
            "cards",
            "SELECT id, deck, kind, front, back, extra, tags, suspended, choices, nice, added, asked, reviewed, \
             strong, progress, draft, suggestion FROM {s}cards WHERE live = 1",
        ),
        (
            "prompts",
            "SELECT p.card, p.key, p.ord, p.deck, p.studyable, p.due, p.last_review, p.reps, p.lapses, \
             p.stability, p.difficulty, p.stability_fast, p.nice FROM {s}prompts p \
             JOIN {s}cards c ON c.id = p.card WHERE p.active = 1 AND c.live = 1",
        ),
        (
            "answers counted",
            // Counted, so an answer given back twice shows.
            "SELECT r.card, r.key, r.grade, r.mode, r.at, r.duration, count(*) FROM {s}reviews r \
             JOIN {s}cards c ON c.id = r.card WHERE c.live = 1 \
             AND NOT EXISTS (SELECT 1 FROM {s}retracted x WHERE x.device = r.device AND x.seq = r.seq) \
             GROUP BY 1, 2, 3, 4, 5, 6",
        ),
        // Known settings are compared by meaning in `same_as`: a default
        // written back reads as no row.
        ("other settings", "SELECT name, value FROM {s}settings WHERE name NOT IN ({known})"),
    ];
    let known: Vec<String> =
        Setting::ALL.iter().map(|s| format!("'{}'", s.name())).chain(["'rewinds'".to_owned()]).collect();
    let mut out = Vec::new();
    for (what, sql) in checks {
        let sql = sql.replace("{known}", &known.join(", "));
        let (here, there) = (sql.replace("{s}", "main."), sql.replace("{s}", "o."));
        let count = |a: &str, b: &str| -> i64 {
            conn.query_row(&format!("SELECT count(*) FROM ({a} EXCEPT {b})"), [], |r| r.get(0)).unwrap()
        };
        let n = count(&here, &there) + count(&there, &here);
        if n > 0 {
            out.push((what, n));
        }
    }
    out
}

fn same_as(lib: &Kept, copy: &Path) {
    assert_eq!(differences(&lib.path, copy), [], "differences from the copy");
    let then = Library::open(copy, Box::new(ManualClock::new(T0))).unwrap();
    assert_eq!(lib.lib.workload().unwrap(), then.workload().unwrap(), "settings");
}

/// 120 cards in 4 decks, a third answered a few times over the days before.
fn built(lib: &mut Kept) -> (Vec<DeckId>, Vec<CardId>, Vec<EventId>) {
    let decks: Vec<DeckId> =
        (0..4).map(|d| lib.lib.create_deck(&format!("Deck {d}"), None).unwrap()).collect();
    let mut cards = Vec::new();
    for (d, deck) in decks.iter().enumerate() {
        let made = (0..30)
            .map(|i| {
                let n = d * 30 + i;
                if n % 7 == 0 {
                    card(CardKind::Cloze, &format!("Term {n} means {{{{c1::meaning}}}} and {{{{c2::use}}}}"))
                } else if n % 5 == 0 {
                    card(CardKind::Reversed, &format!("Word {n}"))
                } else {
                    card(CardKind::Basic, &format!("Question {n}?"))
                }
            })
            .collect();
        cards.extend(lib.lib.add_cards(*deck, made).unwrap());
    }
    let mut answers = Vec::new();
    for (n, id) in cards.iter().enumerate().step_by(3) {
        for r in 0..=(n % 4) {
            lib.at(T0 + i64::try_from(r).unwrap() * 3 * DAY_MS + i64::try_from(n).unwrap() * 1_000);
            answers.push(lib.answer(*id, GRADES[(n + r) % 4]));
        }
    }
    (decks, cards, answers)
}

/// A day's work after the point, of every kind of change.
fn a_days_work(lib: &mut Kept, decks: &[DeckId], cards: &[CardId], old: &[EventId]) {
    let start = T0 + 20 * DAY_MS;
    lib.at(start);
    for n in 0..20 {
        lib.lib.edit_card(cards[n * 3], vec![CardField::Back(format!("Edited {n}"))]).unwrap();
    }
    for n in 0..5 {
        lib.lib.edit_card(cards[n * 3], vec![CardField::Extra(format!("Edited twice {n}"))]).unwrap();
    }
    let mut given = Vec::new();
    for n in 0..40 {
        lib.at(start + HOUR_MS + n * 60_000);
        given.push(
            lib.answer(cards[usize::try_from(n).unwrap() * 2], GRADES[usize::try_from(n).unwrap() % 4]),
        );
    }
    for id in given.iter().step_by(5) {
        lib.lib.retract(*id).unwrap();
    }
    for id in old.iter().step_by(7) {
        lib.lib.retract(*id).unwrap();
    }
    for n in 0..5 {
        lib.lib.delete(EntityRef::Card(cards[100 + n])).unwrap();
    }
    lib.lib.delete(EntityRef::Deck(decks[3])).unwrap();
    let fresh = lib.lib.create_deck("New deck", None).unwrap();
    let added = lib
        .lib
        .add_cards(fresh, (0..10).map(|i| card(CardKind::Basic, &format!("New {i}"))).collect())
        .unwrap();
    for id in added.iter().take(4) {
        lib.answer(*id, Grade::Good);
    }
    lib.lib.set_deck(decks[0], vec![DeckField::Name("Renamed".into())]).unwrap();
    lib.lib.set_deck(decks[0], vec![DeckField::CodeLanguage("rust".into())]).unwrap();
    lib.lib.set_deck(decks[1], vec![DeckField::Parent(Some(decks[2]))]).unwrap();
    lib.lib.set_deck(decks[2], vec![DeckField::Archived(true)]).unwrap();
    for n in 0..4 {
        lib.lib.edit_card(cards[60 + n], vec![CardField::Suspended(true)]).unwrap();
        lib.lib.edit_card(cards[64 + n], vec![CardField::Kind(CardKind::Reversed)]).unwrap();
    }
    // A cloze card answered before: c1 dropped, c3 added and answered.
    let cloze = cards[0];
    lib.lib.edit_card(cloze, vec![CardField::Front("Now {{c2::two}} and {{c3::three}}".into())]).unwrap();
    let c3 = PromptRef { card: cloze, key: PromptKey::Cloze(std::num::NonZeroU16::new(3).unwrap()) };
    lib.lib.review(c3, Grade::Good, StudyMode::Flip, 2_000).unwrap();
    let later = lib.lib.create_collection("Later").unwrap();
    lib.lib.set_deck(decks[1], vec![DeckField::Collection(Some(later))]).unwrap();
    lib.lib.set_setting(Setting::NewPerDay, "35").unwrap();
}

#[test]
fn rewind_a_days_work() {
    let mut lib = open();
    let (decks, cards, old) = built(&mut lib);
    let point = lib.now_point();
    let copy = lib.copy("at-point.kata");
    a_days_work(&mut lib, &decks, &cards, &old);
    assert_ne!(differences(&lib.path, &copy), []);
    lib.at(T0 + 22 * DAY_MS);
    let report = lib.rewind(&point);
    same_as(&lib, &copy);
    assert!(
        report.set > 0 && report.deleted > 0 && report.undone > 0 && report.restored_answers > 0,
        "{report:?}"
    );
}

#[test]
fn rewind_the_rewind() {
    let mut lib = open();
    let (decks, cards, old) = built(&mut lib);
    let point = lib.now_point();
    a_days_work(&mut lib, &decks, &cards, &old);
    let before = lib.copy("before.kata");
    lib.at(T0 + 22 * DAY_MS);
    lib.rewind(&point);
    let record = lib.lib.rewinds().unwrap().pop().unwrap();
    assert_eq!(record.point, point);
    lib.at(T0 + 23 * DAY_MS);
    let undo = lib.lib.undo_point(&record).unwrap();
    lib.rewind(&undo);
    same_as(&lib, &before);
}

#[test]
fn rewind_past_a_big_import() {
    let mut lib = open();
    lib.lib.create_deck("Before", None).unwrap();
    let point = lib.now_point();
    let copy = lib.copy("empty.kata");
    lib.at(T0 + DAY_MS);
    let cards = (0..600)
        .map(|i| ImportCard {
            matched: None,
            take_fields: true,
            keep_edits: false,
            deck: vec!["Imported".into(), format!("Part {}", i % 3)],
            here: Vec::new(),
            new: card(CardKind::Basic, &format!("Imported {i}")),
            source: None,
            added: None,
            suspended: false,
            reviews: (0..i % 4)
                .map(|r| ImportReview {
                    key: PromptKey::Front,
                    grade: Grade::Good,
                    at_ms: T0 - DAY_MS + r * HOUR_MS,
                    duration_ms: 4_000,
                })
                .collect(),
        })
        .collect();
    let batch =
        ImportBatch { collection: ImportCollection::New("Imported".into()), cards, started_ms: T0 + DAY_MS };
    lib.lib.import_batch(&batch).unwrap();
    lib.at(T0 + 2 * DAY_MS);
    let report = lib.rewind(&point);
    same_as(&lib, &copy);
    assert!(report.deleted >= 600, "{report:?}");
}

/// One card from a made-up file, as its `version`, kept edits and all.
fn from_file(
    collection: ImportCollection,
    matched: Option<CardId>,
    front: &str,
    version: i64,
) -> ImportBatch {
    ImportBatch {
        collection,
        cards: vec![ImportCard {
            matched,
            take_fields: true,
            keep_edits: true,
            deck: vec!["Imported".into()],
            here: Vec::new(),
            new: card(CardKind::Basic, front),
            source: Some(kata_core::event::SourceMark { id: "made-up:one".into(), version }),
            added: None,
            suspended: false,
            reviews: Vec::new(),
        }],
        started_ms: T0,
    }
}

fn only_card(lib: &Kept) -> CardId {
    let conn = Connection::open(&lib.path).unwrap();
    let id: Vec<u8> = conn.query_row("SELECT id FROM cards WHERE live = 1", [], |r| r.get(0)).unwrap();
    CardId::from_uuid(uuid::Uuid::from_slice(&id).unwrap())
}

fn front_of(lib: &Kept, id: CardId) -> String {
    lib.lib.card(id).unwrap().unwrap().front
}

#[test]
fn rewind_past_an_import_that_updated_a_card_leaves_it_unedited() {
    let mut lib = open();
    let first =
        lib.lib.import_batch(&from_file(ImportCollection::New("File".into()), None, "One", 1)).unwrap();
    let id = only_card(&lib);
    let here = ImportCollection::Existing(first.collection.unwrap());
    lib.at(T0 + HOUR_MS);
    let point = lib.now_point();
    lib.at(T0 + 2 * HOUR_MS);
    lib.lib.import_batch(&from_file(here.clone(), Some(id), "Two", 2)).unwrap();
    assert_eq!(front_of(&lib, id), "Two");
    lib.at(T0 + 3 * HOUR_MS);
    lib.rewind(&point);
    assert_eq!(front_of(&lib, id), "One");
    lib.at(T0 + 4 * HOUR_MS);
    lib.lib.import_batch(&from_file(here, Some(id), "Two", 2)).unwrap();
    assert_eq!(front_of(&lib, id), "Two", "not edited here, so importing again takes the file's fields");
}

/// The answers a card holds that aren't undone.
fn answers_counted(lib: &Kept, id: CardId) -> i64 {
    let conn = Connection::open(&lib.path).unwrap();
    conn.query_row(
        "SELECT COUNT(*) FROM reviews r WHERE r.card = ?1
         AND NOT EXISTS (SELECT 1 FROM retracted t WHERE t.device = r.device AND t.seq = r.seq)",
        params![id.as_uuid()],
        |r| r.get(0),
    )
    .unwrap()
}

/// Decision 149: importing a file again after rewinding past it brings
/// back the answers the rewind undid, and never doubles one.
#[test]
fn importing_again_after_a_rewind_brings_its_answers_back() {
    let mut lib = open();
    let first =
        lib.lib.import_batch(&from_file(ImportCollection::New("File".into()), None, "One", 1)).unwrap();
    let id = only_card(&lib);
    let here = ImportCollection::Existing(first.collection.unwrap());
    let mut with_answers = from_file(here, Some(id), "One", 1);
    // Only its answers: so they alone decide whether the deck comes back.
    with_answers.cards[0].take_fields = false;
    with_answers.cards[0].reviews = (0..2)
        .map(|r| ImportReview {
            key: PromptKey::Front,
            grade: Grade::Good,
            at_ms: T0 - DAY_MS + r * HOUR_MS,
            duration_ms: 4_000,
        })
        .collect();
    lib.at(T0 + HOUR_MS);
    let point = lib.now_point();
    lib.at(T0 + 2 * HOUR_MS);
    lib.lib.import_batch(&with_answers).unwrap();
    assert_eq!(answers_counted(&lib, id), 2);
    lib.at(T0 + 3 * HOUR_MS);
    lib.rewind(&point);
    assert_eq!(answers_counted(&lib, id), 0, "the rewind undoes them");
    // Its deck archived meanwhile: answers coming back put it back, as new ones do.
    let conn = Connection::open(&lib.path).unwrap();
    let deck: Vec<u8> =
        conn.query_row("SELECT deck FROM cards WHERE id = ?1", params![id.as_uuid()], |r| r.get(0)).unwrap();
    lib.lib
        .set_archived(EntityRef::Deck(DeckId::from_uuid(uuid::Uuid::from_slice(&deck).unwrap())), true)
        .unwrap();
    assert_eq!(lib.lib.archived().unwrap().len(), 1);
    lib.at(T0 + 4 * HOUR_MS);
    let again = lib.lib.import_batch(&with_answers).unwrap();
    assert_eq!(answers_counted(&lib, id), 2, "importing again brings them back");
    assert!(lib.lib.archived().unwrap().is_empty(), "and puts its deck back");
    assert_eq!(again.reviews, 2);
    lib.at(T0 + 5 * HOUR_MS);
    let third = lib.lib.import_batch(&with_answers).unwrap();
    assert_eq!(answers_counted(&lib, id), 2, "and never doubles them");
    assert_eq!(third.reviews, 0);
}

/// A file that lists an undone answer twice, imported on a device whose
/// clock is behind the answers, gives each back once and at its own time,
/// so importing again finds it live and gives nothing more.
#[test]
fn an_answer_given_back_keeps_its_time_and_comes_back_once() {
    let mut lib = open();
    let first =
        lib.lib.import_batch(&from_file(ImportCollection::New("File".into()), None, "One", 1)).unwrap();
    let id = only_card(&lib);
    let mut with_answers =
        from_file(ImportCollection::Existing(first.collection.unwrap()), Some(id), "One", 1);
    with_answers.cards[0].take_fields = false;
    let answer =
        ImportReview { key: PromptKey::Front, grade: Grade::Good, at_ms: T0 - DAY_MS, duration_ms: 4_000 };
    with_answers.cards[0].reviews = vec![answer, answer];
    lib.at(T0 + HOUR_MS);
    let point = lib.now_point();
    lib.at(T0 + 2 * HOUR_MS);
    lib.lib.import_batch(&with_answers).unwrap();
    assert_eq!(answers_counted(&lib, id), 1);
    lib.at(T0 + 3 * HOUR_MS);
    lib.rewind(&point);
    assert_eq!(answers_counted(&lib, id), 0);
    // This device's clock is behind: the import starts before the answer.
    with_answers.started_ms = T0 - 2 * DAY_MS;
    lib.at(T0 + 4 * HOUR_MS);
    let again = lib.lib.import_batch(&with_answers).unwrap();
    assert_eq!((again.reviews, again.moved_from_future, answers_counted(&lib, id)), (1, 0, 1));
    lib.at(T0 + 5 * HOUR_MS);
    lib.lib.import_batch(&with_answers).unwrap();
    assert_eq!(answers_counted(&lib, id), 1, "found live at its own time, so not given again");
}

#[test]
fn rewind_past_an_import_keeps_an_edit_made_before_the_point() {
    let mut lib = open();
    let first =
        lib.lib.import_batch(&from_file(ImportCollection::New("File".into()), None, "One", 1)).unwrap();
    let id = only_card(&lib);
    let here = ImportCollection::Existing(first.collection.unwrap());
    lib.at(T0 + HOUR_MS);
    lib.lib.edit_card(id, vec![CardField::Front("Mine".into())]).unwrap();
    lib.at(T0 + 2 * HOUR_MS);
    let point = lib.now_point();
    lib.at(T0 + 3 * HOUR_MS);
    // Taking the file's fields over the edit: asked for without keeping edits.
    let mut over = from_file(here.clone(), Some(id), "Two", 2);
    over.cards[0].keep_edits = false;
    lib.lib.import_batch(&over).unwrap();
    lib.at(T0 + 4 * HOUR_MS);
    lib.rewind(&point);
    assert_eq!(front_of(&lib, id), "Mine");
    lib.at(T0 + 5 * HOUR_MS);
    lib.lib.import_batch(&from_file(here, Some(id), "Two", 2)).unwrap();
    assert_eq!(front_of(&lib, id), "Mine", "edited here before the point, so the edit is kept");
}

#[test]
fn rewind_to_before_a_deck_was_made() {
    let mut lib = open();
    lib.lib.create_deck("Kept", None).unwrap();
    let point = lib.now_point();
    let copy = lib.copy("point.kata");
    lib.at(T0 + HOUR_MS);
    let deck = lib.lib.create_deck("Made later", None).unwrap();
    let id = lib.lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    lib.answer(id, Grade::Good);
    lib.rewind(&point);
    same_as(&lib, &copy);
    let names: Vec<String> = lib.lib.decks(&Day::utc(T0)).unwrap().into_iter().map(|d| d.name).collect();
    assert_eq!(names, ["Kept"]);
}

#[test]
fn rewind_past_a_settings_change() {
    let mut lib = open();
    lib.lib.set_setting(Setting::EarlyDays, "4").unwrap();
    let point = lib.now_point();
    let copy = lib.copy("point.kata");
    lib.at(T0 + HOUR_MS);
    lib.lib.set_setting(Setting::EarlyDays, "7").unwrap();
    lib.lib.set_setting(Setting::NewPerDay, "50").unwrap();
    lib.lib.set_setting(Setting::EasyDays, "[6, 7]").unwrap();
    lib.rewind(&point);
    same_as(&lib, &copy);
    let workload = lib.lib.workload().unwrap();
    assert_eq!((workload.early_days, workload.new_per_day), (4, 20));
    assert_eq!(workload.easy_days, [0_u8; 0]);
}

#[test]
fn rewind_restores_an_answer_undone_after_the_point() {
    let mut lib = open();
    let deck = lib.lib.create_deck("D", None).unwrap();
    let id = lib.lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    let given = lib.answer(id, Grade::Good);
    let point = lib.now_point();
    let copy = lib.copy("point.kata");
    lib.at(T0 + HOUR_MS);
    lib.lib.retract(given).unwrap();
    let report = lib.rewind(&point);
    assert_eq!(report.restored_answers, 1);
    same_as(&lib, &copy);
}

/// Two devices, each offline, undo the same answer after the point: the
/// rewind gives it back once.
#[test]
fn an_answer_undone_on_two_devices_comes_back_once() {
    let mut a = open();
    let mut b = open();
    let deck = a.lib.create_deck("D", None).unwrap();
    let id = a.lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    let given = a.answer(id, Grade::Good);
    exchange(&mut a.lib, &mut b.lib);
    let point = a.now_point();
    a.at(T0 + HOUR_MS);
    a.lib.retract(given).unwrap();
    b.at(T0 + HOUR_MS + 5 * 60_000);
    b.lib.retract(given).unwrap();
    exchange(&mut a.lib, &mut b.lib);
    a.at(T0 + 2 * HOUR_MS);
    let report = a.rewind(&point);
    assert_eq!(report.restored_answers, 1);
    assert_eq!(answers_counted(&a, id), 1);
}

/// An answer given back never brings back a card deleted at the point:
/// another device, offline, undid it after the point.
#[test]
fn an_answer_given_back_leaves_its_deleted_card_deleted() {
    let mut a = open();
    let mut b = open();
    let deck = a.lib.create_deck("D", None).unwrap();
    let id = a.lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    let given = a.answer(id, Grade::Good);
    exchange(&mut a.lib, &mut b.lib);
    a.at(T0 + 60_000);
    a.lib.delete(EntityRef::Card(id)).unwrap();
    let point = a.now_point();
    let copy = a.copy("point.kata");
    b.at(T0 + HOUR_MS);
    b.lib.retract(given).unwrap();
    exchange(&mut a.lib, &mut b.lib);
    a.at(T0 + 2 * HOUR_MS);
    a.rewind(&point);
    assert!(a.lib.card(id).unwrap().is_none(), "still deleted");
    same_as(&a, &copy);
}

/// Nor one the rewind deletes again: deleted at the point, brought back
/// from Recently deleted since.
#[test]
fn an_answer_given_back_leaves_a_card_the_rewind_deletes_deleted() {
    let mut a = open();
    let mut b = open();
    let deck = a.lib.create_deck("D", None).unwrap();
    let id = a.lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    let given = a.answer(id, Grade::Good);
    exchange(&mut a.lib, &mut b.lib);
    a.at(T0 + 60_000);
    a.lib.delete(EntityRef::Card(id)).unwrap();
    let point = a.now_point();
    let copy = a.copy("point.kata");
    a.at(T0 + HOUR_MS);
    a.lib.restore_deleted(EntityRef::Card(id)).unwrap();
    b.at(T0 + HOUR_MS);
    b.lib.retract(given).unwrap();
    exchange(&mut a.lib, &mut b.lib);
    a.at(T0 + 2 * HOUR_MS);
    a.rewind(&point);
    assert!(a.lib.card(id).unwrap().is_none(), "deleted again");
    same_as(&a, &copy);
}

/// An answer already undone at the point stays undone, though another
/// device, offline, undid it again after the point.
#[test]
fn an_answer_undone_before_the_point_stays_undone() {
    let mut a = open();
    let mut b = open();
    let deck = a.lib.create_deck("D", None).unwrap();
    let id = a.lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    let given = a.answer(id, Grade::Good);
    exchange(&mut a.lib, &mut b.lib);
    a.at(T0 + 60_000);
    a.lib.retract(given).unwrap();
    let point = a.now_point();
    b.at(T0 + HOUR_MS);
    b.lib.retract(given).unwrap();
    exchange(&mut a.lib, &mut b.lib);
    a.at(T0 + 2 * HOUR_MS);
    let report = a.rewind(&point);
    assert_eq!(report.restored_answers, 0);
    assert_eq!(answers_counted(&a, id), 0);
}

/// A change suggested after the point is gone after the rewind, as it
/// wasn't waiting then.
#[test]
fn a_suggestion_made_after_the_point_is_rewound_away() {
    let mut lib = open();
    let deck = lib.lib.create_deck("D", None).unwrap();
    let id = lib.lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    let point = lib.now_point();
    let copy = lib.copy("point.kata");
    lib.at(T0 + HOUR_MS);
    let note = DraftNote { by: "Test Assistant".into(), source: None, passage: None };
    lib.lib
        .suggest(
            id,
            Suggestion { front: Some("Q, reworded".into()), back: None, extra: None, tags: None, note },
        )
        .unwrap();
    lib.rewind(&point);
    assert_eq!(lib.lib.card(id).unwrap().unwrap().suggestion, None);
    same_as(&lib, &copy);
}

/// A deck deleted on one device while another, offline, added a card to
/// it still shows through that card; renamed after the point, a rewind
/// gives it its name back.
#[test]
fn a_deck_shown_through_a_card_gets_its_name_back() {
    let mut a = open();
    let mut b = open();
    let deck = a.lib.create_deck("Old", None).unwrap();
    exchange(&mut a.lib, &mut b.lib);
    b.at(T0 + 60_000);
    b.lib.add_card(deck, card(CardKind::Basic, "K")).unwrap();
    a.at(T0 + 120_000);
    a.lib.delete(EntityRef::Deck(deck)).unwrap();
    exchange(&mut a.lib, &mut b.lib);
    let point = a.now_point();
    a.at(T0 + HOUR_MS);
    a.lib.set_deck(deck, vec![DeckField::Name("New".into())]).unwrap();
    a.at(T0 + 2 * HOUR_MS);
    a.rewind(&point);
    let names: Vec<String> =
        a.lib.decks(&Day::utc(T0)).unwrap().into_iter().filter(|d| d.id == deck).map(|d| d.name).collect();
    assert_eq!(names, ["Old"]);
}

/// The same, when the deck was deleted again since: renaming it brought
/// it back, and the rewind still gives it its old name.
#[test]
fn a_deck_shown_through_a_card_and_deleted_again_gets_its_name_back() {
    let mut a = open();
    let mut b = open();
    let deck = a.lib.create_deck("Old", None).unwrap();
    exchange(&mut a.lib, &mut b.lib);
    b.at(T0 + 60_000);
    b.lib.add_card(deck, card(CardKind::Basic, "K")).unwrap();
    a.at(T0 + 120_000);
    a.lib.delete(EntityRef::Deck(deck)).unwrap();
    exchange(&mut a.lib, &mut b.lib);
    let point = a.now_point();
    a.at(T0 + HOUR_MS);
    a.lib.set_deck(deck, vec![DeckField::Name("New".into())]).unwrap();
    a.at(T0 + HOUR_MS + 60_000);
    a.lib.delete(EntityRef::Deck(deck)).unwrap();
    a.at(T0 + 2 * HOUR_MS);
    assert_eq!(a.lib.rewind_preview(&point).unwrap().added, 0, "nothing made since is removed");
    a.rewind(&point);
    let names: Vec<String> =
        a.lib.decks(&Day::utc(T0)).unwrap().into_iter().filter(|d| d.id == deck).map(|d| d.name).collect();
    assert_eq!(names, ["Old"]);
}

#[test]
fn cards_the_rewind_deletes_keep_their_answers() {
    let mut lib = open();
    let deck = lib.lib.create_deck("D", None).unwrap();
    let before = lib.now_point();
    lib.at(T0 + HOUR_MS);
    let id = lib.lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    lib.answer(id, Grade::Good);
    let with_card = lib.copy("with-card.kata");
    lib.at(T0 + 2 * HOUR_MS);
    let report = lib.rewind(&before);
    assert_eq!((report.deleted, report.undone), (1, 0), "the answer isn't undone: its card goes");
    assert!(lib.lib.card(id).unwrap().is_none());
    // Rewinding the rewind brings the card back with its answer.
    lib.at(T0 + 3 * HOUR_MS);
    let record = lib.lib.rewinds().unwrap().pop().unwrap();
    let undo = lib.lib.undo_point(&record).unwrap();
    lib.rewind(&undo);
    same_as(&lib, &with_card);
}

#[test]
fn the_preview_counts_only_changes_after_the_point() {
    let mut lib = open();
    let deck = lib.lib.create_deck("D", None).unwrap();
    let ids =
        lib.lib.add_cards(deck, (0..5).map(|i| card(CardKind::Basic, &format!("Q{i}"))).collect()).unwrap();
    lib.answer(ids[0], Grade::Good);
    let point = lib.now_point();
    lib.at(T0 + HOUR_MS);
    lib.answer(ids[1], Grade::Good);
    lib.answer(ids[2], Grade::Again);
    lib.lib.edit_card(ids[3], vec![CardField::Back("Changed".into())]).unwrap();
    lib.lib.delete(EntityRef::Card(ids[4])).unwrap();
    let other = lib.lib.create_deck("New", None).unwrap();
    lib.lib.add_card(other, card(CardKind::Basic, "New")).unwrap();
    lib.lib.set_setting(Setting::NewPerDay, "40").unwrap();
    let preview = lib.lib.rewind_preview(&point).unwrap();
    assert_eq!(
        (preview.answers, preview.edits, preview.added, preview.deleted, preview.settings),
        (2, 1, 2, 1, 1),
        "{preview:?}"
    );
    assert_eq!(preview.missing_images, [""; 0]);
}

#[test]
fn the_preview_says_what_the_rewind_will_do() {
    let mut lib = open();
    let deck = lib.lib.create_deck("D", None).unwrap();
    let ids =
        lib.lib.add_cards(deck, (0..3).map(|i| card(CardKind::Basic, &format!("Q{i}"))).collect()).unwrap();
    let given = lib.answer(ids[0], Grade::Good);
    let point = lib.now_point();
    lib.at(T0 + HOUR_MS);
    // Made and deleted since: the rewind neither removes nor brings it back.
    let passing = lib.lib.add_card(deck, card(CardKind::Basic, "Passing")).unwrap();
    lib.lib.delete(EntityRef::Card(passing)).unwrap();
    // Answered and undone since: nothing to undo.
    let undone = lib.answer(ids[1], Grade::Good);
    lib.lib.retract(undone).unwrap();
    // Answered before the point, undone since: the rewind gives it back.
    lib.lib.retract(given).unwrap();
    let preview = lib.lib.rewind_preview(&point).unwrap();
    assert_eq!(
        (preview.answers, preview.restored_answers, preview.added, preview.deleted, preview.edits),
        (0, 1, 0, 0, 0),
        "{preview:?}"
    );
    lib.at(T0 + 2 * HOUR_MS);
    let report = lib.rewind(&point);
    assert_eq!((report.undone, report.restored_answers, report.deleted), (0, 1, 0), "{report:?}");
}

#[test]
fn points_are_hours_with_changes_newest_first() {
    let mut lib = open();
    let deck = lib.lib.create_deck("D", None).unwrap();
    lib.at(H0 + 5 * HOUR_MS + 10);
    lib.lib.add_card(deck, card(CardKind::Basic, "Q1")).unwrap();
    lib.at(H0 + 5 * HOUR_MS + 50 * 60_000);
    lib.lib.add_card(deck, card(CardKind::Basic, "Q2")).unwrap();
    lib.at(H0 + 9 * HOUR_MS + 1);
    lib.lib.add_card(deck, card(CardKind::Basic, "Q3")).unwrap();
    let hours: Vec<i64> = lib.lib.rewind_points().unwrap().iter().map(|p| p.hour_ms).collect();
    assert_eq!(hours, [H0 + 9 * HOUR_MS, H0 + 5 * HOUR_MS, H0 - HOUR_MS]);
    let keys: Vec<RewindPoint> = lib.lib.rewind_points().unwrap();
    assert!(keys.windows(2).all(|w| w[0].key > w[1].key));
}

#[test]
fn a_rewind_keeps_the_points_own_hour_whole() {
    let mut lib = open();
    let deck = lib.lib.create_deck("D", None).unwrap();
    lib.at(H0 + 5 * HOUR_MS + 10);
    lib.lib.add_card(deck, card(CardKind::Basic, "Early in the hour")).unwrap();
    lib.at(H0 + 5 * HOUR_MS + 59 * 60_000);
    lib.lib.add_card(deck, card(CardKind::Basic, "Late in the hour")).unwrap();
    lib.at(H0 + 6 * HOUR_MS + 1);
    lib.lib.add_card(deck, card(CardKind::Basic, "The next hour")).unwrap();
    let points = lib.lib.rewind_points().unwrap();
    let five = points.iter().find(|p| p.hour_ms == H0 + 5 * HOUR_MS).unwrap();
    lib.at(H0 + 7 * HOUR_MS);
    lib.rewind(&five.key.clone());
    let total: u32 = lib.lib.decks(&Day::utc(T0)).unwrap().iter().map(|d| d.total).sum();
    assert_eq!(total, 2, "both of the hour's cards stay");
}

#[test]
fn undo_this_rewind_works_after_a_restart_and_on_another_device() {
    let mut a = open();
    let deck = a.lib.create_deck("D", None).unwrap();
    let point = a.now_point();
    a.at(T0 + HOUR_MS);
    a.lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    let before = a.copy("before.kata");
    a.at(T0 + 2 * HOUR_MS);
    a.rewind(&point);
    // After a restart, the record is still there.
    drop(a.lib);
    a.lib = Library::open(&a.path, Box::new(a.clock.clone())).unwrap();
    assert_eq!(a.lib.rewinds().unwrap().len(), 1);
    // On another device, which takes everything in, the same.
    let mut b = open();
    exchange(&mut a.lib, &mut b.lib);
    let record = b.lib.rewinds().unwrap().pop().unwrap();
    b.at(T0 + 3 * HOUR_MS);
    let undo = b.lib.undo_point(&record).unwrap();
    b.rewind(&undo);
    exchange(&mut a.lib, &mut b.lib);
    same_as(&a, &before);
    same_as(&b, &before);
}

#[test]
fn rewinds_on_two_devices_offline_can_both_be_undone() {
    let mut a = open();
    let mut b = open();
    let deck = a.lib.create_deck("D", None).unwrap();
    exchange(&mut a.lib, &mut b.lib);
    let point = a.now_point();
    a.at(T0 + HOUR_MS);
    a.lib.add_card(deck, card(CardKind::Basic, "From a")).unwrap();
    b.at(T0 + HOUR_MS + 5);
    b.lib.add_card(deck, card(CardKind::Basic, "From b")).unwrap();
    // Each rewinds before hearing of the other's.
    a.at(T0 + 2 * HOUR_MS);
    a.rewind(&point);
    b.at(T0 + 2 * HOUR_MS + 5);
    b.rewind(&point);
    exchange(&mut a.lib, &mut b.lib);
    for lib in [&a.lib, &b.lib] {
        let firsts: Vec<String> = lib.rewinds().unwrap().into_iter().map(|r| r.first_change).collect();
        assert_eq!(firsts.len(), 2, "both rewinds can be undone: {firsts:?}");
        assert_ne!(firsts[0], firsts[1], "each its own rewind");
    }
    assert_eq!(a.lib.rewinds().unwrap(), b.lib.rewinds().unwrap(), "the same list on both");
    // Each undoes from a point of its own, just before its rewind.
    let undos: Vec<_> = a.lib.rewinds().unwrap().iter().map(|r| a.lib.undo_point(r).unwrap()).collect();
    assert_ne!(undos[0], undos[1], "two points: {undos:?}");
}

#[test]
fn the_preview_lists_images_it_cant_bring_back() {
    let mut lib = open();
    let deck = lib.lib.create_deck("D", None).unwrap();
    let png = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', 0, 0, 0, 13];
    let kept = lib.lib.add_media(&png).unwrap();
    let mut gif = b"GIF89a".to_vec();
    gif.extend([1, 2, 3]);
    let lost = lib.lib.add_media(&gif).unwrap();
    let id = lib.lib.add_card(deck, card(CardKind::Basic, &format!("![]({kept}) and ![]({lost})"))).unwrap();
    let point = lib.now_point();
    lib.at(T0 + HOUR_MS);
    lib.lib.edit_card(id, vec![CardField::Front("No images now".into())]).unwrap();
    let name = lost.trim_start_matches("media/");
    std::fs::remove_file(lib.dir.path().join("media").join(name)).unwrap();
    let preview = lib.lib.rewind_preview(&point).unwrap();
    assert_eq!(preview.missing_images, [name.to_owned()]);
}

/// Decision 92: changes a device made offline, after the point, come in on
/// top of the rewind, on both devices alike.
#[test]
fn an_offline_devices_changes_come_in_on_top() {
    let mut a = open();
    let mut b = open();
    let deck = a.lib.create_deck("D", None).unwrap();
    let ids = a.lib.add_cards(deck, vec![card(CardKind::Basic, "Q1"), card(CardKind::Basic, "Q2")]).unwrap();
    exchange(&mut a.lib, &mut b.lib);
    let point = a.now_point();
    a.at(T0 + HOUR_MS);
    a.lib.edit_card(ids[0], vec![CardField::Front("Changed on a".into())]).unwrap();
    // b, offline, changes a field the rewind won't set, and answers.
    b.at(T0 + HOUR_MS + 5);
    b.lib.edit_card(ids[1], vec![CardField::Extra("Note from b".into())]).unwrap();
    b.answer(ids[1], Grade::Good);
    a.at(T0 + 2 * HOUR_MS);
    a.rewind(&point);
    exchange(&mut a.lib, &mut b.lib);
    for lib in [&a.lib, &b.lib] {
        assert_eq!(lib.card(ids[0]).unwrap().unwrap().front, "Q1");
        let second = lib.card(ids[1]).unwrap().unwrap();
        assert_eq!(second.extra, "Note from b");
        let reviewed: u32 =
            lib.decks(&Day::utc(T0 + HOUR_MS)).unwrap().iter().map(|d| d.reviewed_today).sum();
        assert_eq!(reviewed, 1);
    }
}

/// Decision 92: the sync screen says when changes from before the last
/// rewind come in on top of it; changes made after it don't.
#[test]
fn changes_from_before_the_last_rewind_are_noticed_as_they_arrive() {
    let mut a = open();
    let mut b = open();
    let deck = a.lib.create_deck("D", None).unwrap();
    let ids = a.lib.add_cards(deck, vec![card(CardKind::Basic, "Q1"), card(CardKind::Basic, "Q2")]).unwrap();
    exchange(&mut a.lib, &mut b.lib);
    let point = a.now_point();
    assert_eq!(a.lib.late_for_rewind(a.lib.change_mark().unwrap()).unwrap(), None, "no rewind yet");
    a.at(T0 + HOUR_MS);
    a.lib.edit_card(ids[0], vec![CardField::Front("Changed on a".into())]).unwrap();
    b.at(T0 + HOUR_MS + 5);
    b.lib.edit_card(ids[1], vec![CardField::Extra("Note from b".into())]).unwrap();
    a.at(T0 + 2 * HOUR_MS);
    a.rewind(&point);
    let rewind = a.lib.rewinds().unwrap().pop().unwrap();
    let mark = a.lib.change_mark().unwrap();
    assert_eq!(a.lib.late_for_rewind(mark).unwrap(), None, "the rewind's own changes aren't late");
    // A new device takes in the rewinder's work and the rewind together.
    let mut c = open();
    let c_mark = c.lib.change_mark().unwrap();
    exchange(&mut a.lib, &mut c.lib);
    assert_eq!(c.lib.late_for_rewind(c_mark).unwrap(), None, "the rewinder's own earlier work was there");
    exchange(&mut a.lib, &mut b.lib);
    assert_eq!(a.lib.late_for_rewind(mark).unwrap(), Some(rewind.first_change.clone()));
    // Work b does after it has the rewind isn't late.
    b.at(T0 + 3 * HOUR_MS);
    b.lib.edit_card(ids[0], vec![CardField::Extra("Later".into())]).unwrap();
    let mark = a.lib.change_mark().unwrap();
    exchange(&mut a.lib, &mut b.lib);
    assert_eq!(a.lib.late_for_rewind(mark).unwrap(), None);
}

/// A device that was offline takes in another device's changes and the
/// rewind that undid them together: none came late, so nothing is said.
#[test]
fn changes_the_rewinder_had_and_undid_arent_late_on_a_device_that_was_offline() {
    let (mut a, mut b, mut c) = (open(), open(), open());
    let deck = a.lib.create_deck("D", None).unwrap();
    let ids = a.lib.add_cards(deck, vec![card(CardKind::Basic, "Q1"), card(CardKind::Basic, "Q2")]).unwrap();
    exchange(&mut a.lib, &mut b.lib);
    exchange(&mut a.lib, &mut c.lib);
    let point = a.now_point();
    b.at(T0 + HOUR_MS);
    b.lib.edit_card(ids[1], vec![CardField::Extra("Note from b".into())]).unwrap();
    // An answer too, which the rewind undoes.
    b.answer(ids[0], Grade::Good);
    exchange(&mut a.lib, &mut b.lib);
    a.at(T0 + 2 * HOUR_MS);
    a.rewind(&point);
    assert_eq!(a.lib.card(ids[1]).unwrap().unwrap().extra, "", "the rewind undid b's note");
    let c_mark = c.lib.change_mark().unwrap();
    exchange(&mut a.lib, &mut c.lib);
    assert_eq!(c.lib.card(ids[1]).unwrap().unwrap().extra, "");
    assert_eq!(c.lib.late_for_rewind(c_mark).unwrap(), None, "b's work was undone by the rewind, not late");
}

/// Cards and decks another device added after the point, and its answers
/// on them, are removed by the rewind's deletes: not late either.
#[test]
fn what_another_device_added_and_the_rewind_removed_isnt_late() {
    let (mut a, mut b, mut c) = (open(), open(), open());
    let deck = a.lib.create_deck("D", None).unwrap();
    a.lib.add_cards(deck, vec![card(CardKind::Basic, "Q1")]).unwrap();
    exchange(&mut a.lib, &mut b.lib);
    exchange(&mut a.lib, &mut c.lib);
    let point = a.now_point();
    b.at(T0 + HOUR_MS);
    let added = b.lib.add_cards(deck, vec![card(CardKind::Basic, "New on b")]).unwrap();
    b.answer(added[0], Grade::Good);
    b.lib.create_deck("New deck on b", None).unwrap();
    exchange(&mut a.lib, &mut b.lib);
    a.at(T0 + 2 * HOUR_MS);
    a.rewind(&point);
    assert!(a.lib.card(added[0]).unwrap().is_none(), "the rewind removed b's card");
    let c_mark = c.lib.change_mark().unwrap();
    exchange(&mut a.lib, &mut c.lib);
    assert_eq!(
        c.lib.late_for_rewind(c_mark).unwrap(),
        None,
        "b's additions were undone by the rewind, not late"
    );
}

#[test]
fn a_rewind_on_one_of_three_devices_converges() {
    let (mut a, mut b, mut c) = (open(), open(), open());
    let (decks, cards, old) = built(&mut a);
    exchange(&mut a.lib, &mut b.lib);
    exchange(&mut b.lib, &mut c.lib);
    let point = a.now_point();
    a_days_work(&mut a, &decks, &cards, &old);
    c.at(T0 + 20 * DAY_MS);
    c.lib.edit_card(cards[1], vec![CardField::Tags(vec!["from-c".into()])]).unwrap();
    exchange(&mut a.lib, &mut c.lib);
    a.at(T0 + 22 * DAY_MS);
    a.rewind(&point);
    for _ in 0..2 {
        exchange(&mut a.lib, &mut b.lib);
        exchange(&mut b.lib, &mut c.lib);
        exchange(&mut a.lib, &mut c.lib);
    }
    let copy = a.copy("a.kata");
    same_as(&b, &copy);
    same_as(&c, &copy);
}

#[test]
fn progress_counts_up_to_what_the_rewind_touched() {
    let mut lib = open();
    let (decks, cards, old) = built(&mut lib);
    let point = lib.now_point();
    a_days_work(&mut lib, &decks, &cards, &old);
    let last = Counter::new((0, 0));
    lib.lib.rewind(&point, &|done, of| last.set((done, of))).unwrap();
    let (done, of) = last.get();
    assert!(of > 0 && done == of, "{done} of {of}");
}

#[test]
fn a_point_that_isnt_one_is_refused() {
    let mut lib = open();
    assert!(lib.lib.rewind_preview("00ff").is_err());
    assert!(lib.lib.rewind("not a point", &|_, _| {}).is_err());
}

#[test]
fn a_version_9_file_gains_the_indexes_and_rewinds() {
    let mut lib = open();
    let deck = lib.lib.create_deck("D", None).unwrap();
    let point = lib.now_point();
    let copy = lib.copy("point.kata");
    lib.at(T0 + HOUR_MS);
    lib.lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    drop(std::mem::replace(&mut lib.lib, Library::open_in_memory(Box::new(lib.clock.clone())).unwrap()));
    Connection::open(&lib.path)
        .unwrap()
        .execute_batch(&format!("{UNDO_V14} {UNDO_V13} {UNDO_V12} PRAGMA user_version = 11;"))
        .unwrap();
    lib.lib = Library::open(&lib.path, Box::new(lib.clock.clone())).unwrap();
    let indexes: i64 = Connection::open(&lib.path)
        .unwrap()
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE name IN ('events_by_clock', 'events_by_target')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(indexes, 2);
    lib.rewind(&point);
    same_as(&lib, &copy);
}

#[test]
fn what_a_rewind_deletes_is_one_delete_in_recently_deleted() {
    let mut lib = open();
    lib.lib.create_deck("Kept", None).unwrap();
    let point = lib.now_point();
    lib.at(T0 + HOUR_MS);
    let later = lib.lib.create_deck("Later", None).unwrap();
    lib.lib.add_cards(later, vec![card(CardKind::Basic, "one"), card(CardKind::Basic, "two")]).unwrap();
    lib.at(T0 + 2 * HOUR_MS);
    lib.rewind(&point);
    let deleted: Vec<(EntityRef, String, u32, u32)> = lib
        .lib
        .recently_deleted(T0 + 2 * HOUR_MS)
        .unwrap()
        .into_iter()
        .map(|d| (d.what, d.name, d.decks, d.cards))
        .collect();
    assert_eq!(deleted, [(EntityRef::Deck(later), "Later".to_owned(), 1, 2)]);
}

/// A card edited after the point and then edited back has the same text,
/// but counts as edited; the rewind still makes it unedited, as it was.
/// Undoing that rewind makes the card count as edited again, as it did
/// before the rewind: importing again keeps its text.
#[test]
fn undoing_a_rewind_past_an_edit_made_back_keeps_the_card_edited() {
    let mut lib = open();
    let first =
        lib.lib.import_batch(&from_file(ImportCollection::New("File".into()), None, "One", 1)).unwrap();
    let id = only_card(&lib);
    let here = ImportCollection::Existing(first.collection.unwrap());
    lib.at(T0 + HOUR_MS);
    let point = lib.now_point();
    lib.at(T0 + 2 * HOUR_MS);
    lib.lib.edit_card(id, vec![CardField::Front("Changed".into())]).unwrap();
    lib.at(T0 + 3 * HOUR_MS);
    lib.lib.edit_card(id, vec![CardField::Front("One".into())]).unwrap();
    lib.at(T0 + 4 * HOUR_MS);
    lib.rewind(&point);
    let record = lib.lib.rewinds().unwrap().pop().unwrap();
    lib.at(T0 + 5 * HOUR_MS);
    let undo = lib.lib.undo_point(&record).unwrap();
    assert_eq!(lib.lib.rewind_preview(&undo).unwrap().edits, 1, "the undo changes the card back");
    lib.rewind(&undo);
    lib.at(T0 + 6 * HOUR_MS);
    lib.lib.import_batch(&from_file(here, Some(id), "Two", 2)).unwrap();
    assert_eq!(front_of(&lib, id), "One", "edited before the rewind, so importing again keeps its text");
}

#[test]
fn rewind_past_an_edit_made_back_still_leaves_the_card_unedited() {
    let mut lib = open();
    let first =
        lib.lib.import_batch(&from_file(ImportCollection::New("File".into()), None, "One", 1)).unwrap();
    let id = only_card(&lib);
    let here = ImportCollection::Existing(first.collection.unwrap());
    lib.at(T0 + HOUR_MS);
    let point = lib.now_point();
    lib.at(T0 + 2 * HOUR_MS);
    lib.lib.edit_card(id, vec![CardField::Front("Changed".into())]).unwrap();
    lib.at(T0 + 3 * HOUR_MS);
    lib.lib.edit_card(id, vec![CardField::Front("One".into())]).unwrap();
    lib.at(T0 + 4 * HOUR_MS);
    // The preview counts the change the rewind makes: the card unedited again.
    assert_eq!(lib.lib.rewind_preview(&point).unwrap().edits, 1);
    lib.rewind(&point);
    assert_eq!(front_of(&lib, id), "One");
    lib.at(T0 + 5 * HOUR_MS);
    lib.lib.import_batch(&from_file(here, Some(id), "Two", 2)).unwrap();
    assert_eq!(
        front_of(&lib, id),
        "Two",
        "unedited at the point, so importing again takes the file's fields"
    );
}
