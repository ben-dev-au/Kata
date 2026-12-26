// SPDX-License-Identifier: AGPL-3.0-or-later
//! Filtering and sorting a list of cards: what each filter lets through,
//! alone and together, and the order each sort gives, page after page.

use kata_core::CoreError;
use kata_core::clock::ManualClock;
use kata_core::event::{CardField, DeckField};
use kata_core::ids::{CardId, DeckId, PromptKey, PromptRef};
use kata_core::model::{CardKind, Grade, NewCard, StudyMode};
use kata_core::scheduler::DAY_MS;
use kata_core::store::{BrowseQuery, CardSort, CardState, Library, OFTEN_FORGOTTEN, SortKey};

const T0: i64 = 1_764_800_000_000;

struct Shelf {
    lib: Library,
    clock: ManualClock,
    deck: DeckId,
}

fn shelf() -> Shelf {
    let clock = ManualClock::new(T0);
    let mut lib = Library::open_in_memory(Box::new(clock.clone())).unwrap();
    let deck = lib.create_deck("Course", None).unwrap();
    Shelf { lib, clock, deck }
}

fn card(kind: CardKind, front: &str, tags: &[&str]) -> NewCard {
    NewCard {
        kind,
        front: front.into(),
        back: "back".into(),
        extra: String::new(),
        tags: tags.iter().map(|t| (*t).to_owned()).collect(),
    }
}

impl Shelf {
    fn add(&mut self, front: &str) -> CardId {
        self.lib.add_card(self.deck, card(CardKind::Basic, front, &[])).unwrap()
    }

    fn answer(&mut self, id: CardId, grade: Grade) {
        self.lib
            .review(PromptRef { card: id, key: PromptKey::Front }, grade, StudyMode::Flip, 2_000)
            .unwrap();
    }

    /// Answer Easy each time it comes due until it holds over 30 days, then
    /// put the clock back to `at`.
    fn master(&mut self, id: CardId, at: i64) {
        for _ in 0..30 {
            let p = PromptRef { card: id, key: PromptKey::Front };
            let s = self.lib.review(p, Grade::Easy, StudyMode::Flip, 2_000).unwrap().schedule;
            if s.memory.unwrap().stability >= 30.0 {
                self.clock.set(at);
                return;
            }
            self.clock.set(s.due_ms.unwrap());
        }
        panic!("never mastered");
    }

    fn list(&self, query: &BrowseQuery) -> Vec<CardId> {
        let page = self.lib.browse(query, None, 500).unwrap();
        assert_eq!(
            page.total,
            Some(u32::try_from(page.rows.len()).unwrap()),
            "the count is of the same cards"
        );
        page.rows.into_iter().map(|r| r.id).collect()
    }

    fn sorted(&self, key: SortKey, reversed: bool) -> Vec<CardId> {
        self.list(&BrowseQuery { sort: Some(CardSort { key, reversed }), ..BrowseQuery::default() })
    }
}

fn states(of: &[CardState]) -> BrowseQuery {
    BrowseQuery { states: Some(of.to_vec()), ..BrowseQuery::default() }
}

#[test]
fn any_mix_of_states_can_be_shown() {
    use CardState::{Due, Learning, Mastered, New};

    let mut s = shelf();
    let (new, learning, mastered, due) = (s.add("new"), s.add("learning"), s.add("mastered"), s.add("due"));
    s.master(mastered, T0);
    s.answer(due, Grade::Good);
    s.clock.set(T0 + 90 * DAY_MS);
    // Mastered a second time lately, so it isn't due when read.
    s.master(mastered, T0 + 90 * DAY_MS);
    s.answer(learning, Grade::Good);

    assert_eq!(s.list(&states(&[Due, Learning, New])), [new, learning, due], "all but mastered");
    assert_eq!(s.list(&states(&[Mastered])), [mastered]);
    assert_eq!(s.list(&states(&[Due])), [due]);
    assert_eq!(s.list(&states(&[Due, Mastered])), [mastered, due]);
    assert_eq!(s.list(&states(&[New, Mastered])), [new, mastered]);
    assert_eq!(s.list(&states(&[New, Learning, Mastered, Due])), [new, learning, mastered, due]);
    assert_eq!(s.list(&states(&[])), [], "none ticked shows none");
    assert_eq!(s.list(&BrowseQuery::default()), [new, learning, mastered, due], "no filter shows all");
}

#[test]
fn chosen_decks_show_their_own_cards_only() {
    let mut s = shelf();
    let own = s.add("own");
    let inside = s.lib.create_deck("Histology", None).unwrap();
    s.lib.set_deck(inside, vec![DeckField::Parent(Some(s.deck))]).unwrap();
    let elsewhere = s.lib.create_deck("Elsewhere", None).unwrap();
    let slide = s.lib.add_card(inside, card(CardKind::Basic, "slide", &[])).unwrap();
    let other = s.lib.add_card(elsewhere, card(CardKind::Basic, "other", &[])).unwrap();

    let decks = |of: &[DeckId]| BrowseQuery { decks: Some(of.to_vec()), ..BrowseQuery::default() };
    assert_eq!(s.list(&decks(&[s.deck])), [own]);
    assert_eq!(s.list(&decks(&[inside, elsewhere])), [slide, other]);
    let within = BrowseQuery { deck: Some(s.deck), ..decks(&[inside, elsewhere]) };
    assert_eq!(s.list(&within), [slide], "only decks of the list's own deck");
    assert_eq!(s.list(&decks(&[])), []);
}

#[test]
fn chosen_types_show() {
    let mut s = shelf();
    let deck = s.deck;
    let ids = s
        .lib
        .add_cards(
            deck,
            vec![
                card(CardKind::Basic, "basic", &[]),
                card(CardKind::Cloze, "{{c1::cloze}}", &[]),
                card(CardKind::Typed, "typed", &[]),
            ],
        )
        .unwrap();
    let kinds = |of: &[CardKind]| BrowseQuery { kinds: Some(of.to_vec()), ..BrowseQuery::default() };
    assert_eq!(s.list(&kinds(&[CardKind::Cloze, CardKind::Typed])), ids[1..]);
    assert_eq!(s.list(&kinds(&[CardKind::Reversed])), []);
    assert_eq!(s.list(&kinds(&[])), []);
}

#[test]
fn any_chosen_tag_shows_a_card_and_takes_the_tags_under_it() {
    let mut s = shelf();
    let deck = s.deck;
    let ids = s
        .lib
        .add_cards(
            deck,
            vec![
                card(CardKind::Basic, "a", &["cells"]),
                card(CardKind::Basic, "b", &["Cells::Mitosis", "exam"]),
                card(CardKind::Basic, "c", &["cellsap"]),
                card(CardKind::Basic, "d", &["50%_off*"]),
                card(CardKind::Basic, "e", &[]),
            ],
        )
        .unwrap();
    let tags = |of: &[&str]| BrowseQuery {
        tags: Some(of.iter().map(|t| (*t).to_owned()).collect()),
        ..BrowseQuery::default()
    };
    assert_eq!(s.list(&tags(&["CELLS"])), ids[..2], "case aside, and what sits under it");
    assert_eq!(s.list(&tags(&["exam", "cellsap"])), ids[1..3]);
    assert_eq!(s.list(&tags(&["50%_off*"])), ids[3..4], "marks are only text");
    assert_eq!(s.list(&tags(&["cell*"])), [], "no pattern: a tag is what it says");
    assert_eq!(s.list(&tags(&[])), []);
}

#[test]
fn often_forgotten_is_learnt_then_wrong_several_times() {
    let mut s = shelf();
    let (often, once, new) = (s.add("often"), s.add("once"), s.add("new"));
    for id in [often, once] {
        s.answer(id, Grade::Good);
    }
    s.clock.set(T0 + DAY_MS);
    s.answer(once, Grade::Again);
    for n in 0..OFTEN_FORGOTTEN {
        assert_eq!(s.list(&BrowseQuery { forgotten: true, ..BrowseQuery::default() }), [], "after {n}");
        s.clock.set(T0 + i64::from(n + 2) * DAY_MS);
        s.answer(often, Grade::Again);
    }
    assert_eq!(s.list(&BrowseQuery { forgotten: true, ..BrowseQuery::default() }), [often]);
    let _ = new;
}

#[test]
fn suspended_cards_can_be_left_out_or_shown_alone() {
    let mut s = shelf();
    let (kept, set_aside) = (s.add("kept"), s.add("set aside"));
    s.lib.edit_card(set_aside, vec![CardField::Suspended(true)]).unwrap();
    let suspended = |only| BrowseQuery { suspended: only, ..BrowseQuery::default() };
    assert_eq!(s.list(&suspended(None)), [kept, set_aside]);
    assert_eq!(s.list(&suspended(Some(false))), [kept]);
    assert_eq!(s.list(&suspended(Some(true))), [set_aside]);
    let rows = s.lib.browse(&BrowseQuery::default(), None, 10).unwrap().rows;
    assert_eq!(rows.iter().map(|r| r.suspended).collect::<Vec<_>>(), [false, true]);
}

#[test]
fn filters_narrow_together_with_the_search() {
    let mut s = shelf();
    let deck = s.deck;
    let ids = s
        .lib
        .add_cards(
            deck,
            vec![
                card(CardKind::Basic, "shared one", &["exam"]),
                card(CardKind::Cloze, "shared {{c1::two}}", &["exam"]),
                card(CardKind::Cloze, "shared {{c1::three}}", &[]),
            ],
        )
        .unwrap();
    let both = BrowseQuery {
        text: "shared".into(),
        kinds: Some(vec![CardKind::Cloze]),
        tags: Some(vec!["exam".into()]),
        states: Some(vec![CardState::New]),
        ..BrowseQuery::default()
    };
    assert_eq!(s.list(&both), ids[1..2]);
    let sorted = BrowseQuery { sort: Some(CardSort { key: SortKey::Question, reversed: false }), ..both };
    assert_eq!(s.list(&sorted), ids[1..2]);
}

#[test]
fn never_studied_cards_go_last_whichever_way_a_study_sort_runs() {
    let mut s = shelf();
    let (unseen, early, late, unseen_too) =
        (s.add("unseen"), s.add("early"), s.add("late"), s.add("unseen too"));
    s.answer(early, Grade::Good);
    s.clock.set(T0 + DAY_MS / 2);
    s.answer(late, Grade::Easy);

    for key in [SortKey::Due, SortKey::Studied, SortKey::Known] {
        assert_eq!(s.sorted(key, false), [early, late, unseen, unseen_too], "{key:?}");
        assert_eq!(s.sorted(key, true), [late, early, unseen_too, unseen], "{key:?} reversed");
    }
}

#[test]
fn known_goes_by_a_cards_weakest_prompt() {
    let mut s = shelf();
    let deck = s.deck;
    let both = s.lib.add_card(deck, card(CardKind::Reversed, "both ways", &[])).unwrap();
    let single = s.add("one way");
    s.master(both, T0);
    s.answer(single, Grade::Good);
    // Its other way round was never asked, so it isn't known yet.
    assert_eq!(s.sorted(SortKey::Known, false), [both, single]);
    let rows = s.lib.browse(&BrowseQuery::default(), None, 10).unwrap().rows;
    assert_eq!(rows[0].known, Some(0));
    assert!(rows[1].known.unwrap() >= 1);
}

#[test]
fn a_suspended_card_is_not_due_and_says_so() {
    let mut s = shelf();
    let (asked, set_aside) = (s.add("asked"), s.add("set aside"));
    s.answer(set_aside, Grade::Good);
    s.clock.set(T0 + DAY_MS);
    s.answer(asked, Grade::Good);
    s.lib.edit_card(set_aside, vec![CardField::Suspended(true)]).unwrap();
    assert_eq!(s.sorted(SortKey::Due, false), [asked, set_aside]);
    let rows = s.lib.browse(&BrowseQuery::default(), None, 10).unwrap().rows;
    assert!(rows[0].due.unwrap() > T0 + DAY_MS);
    assert_eq!(rows[1].due, None);
    assert_eq!(rows[1].studied, Some(T0));
}

#[test]
fn added_runs_either_way_across_decks() {
    let mut s = shelf();
    let zoology = s.lib.create_deck("Aardvarks", None).unwrap();
    let first = s.add("first");
    s.clock.set(T0 + 1_000);
    let second = s.lib.add_card(zoology, card(CardKind::Basic, "second", &[])).unwrap();
    s.clock.set(T0 + 2_000);
    let third = s.add("third");
    assert_eq!(s.list(&BrowseQuery::default()), [second, first, third], "deck by deck unless sorted");
    assert_eq!(s.sorted(SortKey::Added, false), [first, second, third]);
    assert_eq!(s.sorted(SortKey::Added, true), [third, second, first]);
    let rows = s.lib.browse(&BrowseQuery::default(), None, 10).unwrap().rows;
    assert_eq!(rows[1].added, T0);
}

#[test]
fn cards_added_together_turn_round_whole() {
    let mut s = shelf();
    let deck = s.deck;
    let ids =
        s.lib.add_cards(deck, (0..5).map(|n| card(CardKind::Basic, &format!("{n}"), &[])).collect()).unwrap();
    let back: Vec<CardId> = ids.iter().rev().copied().collect();
    assert_eq!(s.sorted(SortKey::Added, true), back);
}

#[test]
fn questions_sort_as_they_read() {
    let mut s = shelf();
    let deck = s.deck;
    let ids = s
        .lib
        .add_cards(
            deck,
            vec![
                card(CardKind::Basic, "zebra", &[]),
                card(CardKind::Basic, "\n\n**Ébène** wood", &[]),
                card(CardKind::Basic, "# apple", &[]),
                card(CardKind::Cloze, "{{c1::aaa}} dog", &[]),
                card(CardKind::Basic, "", &[]),
                card(CardKind::Basic, "Dog days", &[]),
            ],
        )
        .unwrap();
    // The cloze sorts by "dog", the words shown: its answer isn't given away.
    let order = [ids[2], ids[3], ids[5], ids[1], ids[0], ids[4]];
    assert_eq!(s.sorted(SortKey::Question, false), order, "nothing to read goes last");
    let mut back: Vec<CardId> = order[..5].iter().rev().copied().collect();
    back.push(ids[4]);
    assert_eq!(s.sorted(SortKey::Question, true), back);
}

#[test]
fn a_cloze_too_long_for_its_row_sorts_by_what_the_row_shows() {
    let mut s = shelf();
    let deck = s.deck;
    // Its closing marks are past what a row reads, so the row blanks it.
    let long = format!("{{{{c1::{}}}}}", "a".repeat(2_100));
    let ids = s
        .lib
        .add_cards(
            deck,
            vec![
                card(CardKind::Cloze, &long, &[]),
                card(CardKind::Basic, "[apple]", &[]),
                card(CardKind::Basic, "bee", &[]),
            ],
        )
        .unwrap();
    let query = BrowseQuery {
        sort: Some(CardSort { key: SortKey::Question, reversed: false }),
        ..BrowseQuery::default()
    };
    let rows = s.lib.browse(&query, None, 10).unwrap().rows;
    let shown = &rows.iter().find(|r| r.id == ids[0]).unwrap().front;
    assert!(!shown.contains('a'), "its answer isn't shown: {shown}");
    // Nothing but marks to read, as its row has it: before any letter.
    assert_eq!(rows.iter().map(|r| r.id).collect::<Vec<_>>(), [ids[0], ids[1], ids[2]]);
}

#[test]
fn sorted_pages_join_without_gaps_or_repeats() {
    let mut s = shelf();
    let deck = s.deck;
    let ids = s
        .lib
        .add_cards(
            deck,
            (0..250).map(|n| card(CardKind::Basic, &format!("card {:03}", (n * 7) % 250), &[])).collect(),
        )
        .unwrap();
    let query = BrowseQuery {
        sort: Some(CardSort { key: SortKey::Question, reversed: false }),
        ..BrowseQuery::default()
    };
    let mut expected: Vec<(usize, CardId)> =
        ids.iter().enumerate().map(|(n, id)| ((n * 7) % 250, *id)).collect();
    expected.sort_unstable();
    let expected: Vec<CardId> = expected.into_iter().map(|(_, id)| id).collect();

    let mut found = Vec::new();
    let mut after: Option<String> = None;
    for turn in 0..20 {
        let page = s.lib.browse(&query, after.as_deref(), 40).unwrap();
        assert_eq!(page.total, (turn == 0).then_some(250));
        found.extend(page.rows.iter().map(|r| r.id));
        after = page.next;
        if after.is_none() {
            break;
        }
    }
    assert_eq!(found, expected);
    for at in [0_u32, 1, 100, 249] {
        let page = s.lib.browse_at(&query, at, 10).unwrap();
        assert_eq!(page.total, Some(250));
        let end = (at as usize + 10).min(250);
        assert_eq!(page.rows.iter().map(|r| r.id).collect::<Vec<_>>(), expected[at as usize..end]);
    }
    let past = s.lib.browse_at(&query, 250, 10).unwrap();
    assert_eq!((past.total, past.rows.len(), past.next), (Some(250), 0, None));
}

#[test]
fn a_change_is_in_the_next_sorted_page() {
    let mut s = shelf();
    let deck = s.deck;
    s.lib
        .add_cards(deck, (0..30).map(|n| card(CardKind::Basic, &format!("m{n:02}"), &[])).collect())
        .unwrap();
    let query = BrowseQuery {
        sort: Some(CardSort { key: SortKey::Question, reversed: false }),
        ..BrowseQuery::default()
    };
    let first = s.lib.browse(&query, None, 10).unwrap();
    let added = s.add("a first");
    let jumped = s.lib.browse_at(&query, 0, 10).unwrap();
    assert_eq!((jumped.total, jumped.rows[0].id), (Some(31), added));
    let on = s.lib.browse(&query, first.next.as_deref(), 10).unwrap();
    assert_eq!(on.rows[0].front, "m09", "rows after the tenth, as they stand now");
}

#[test]
fn another_programs_change_is_in_the_next_sorted_page() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let clock = ManualClock::new(T0);
    let mut ours = Library::open(&path, Box::new(clock.clone())).unwrap();
    let deck = ours.create_deck("Course", None).unwrap();
    ours.add_card(deck, card(CardKind::Basic, "m", &[])).unwrap();
    let query = BrowseQuery {
        sort: Some(CardSort { key: SortKey::Question, reversed: false }),
        ..BrowseQuery::default()
    };
    assert_eq!(ours.browse_at(&query, 0, 10).unwrap().total, Some(1));
    let mut theirs = Library::open(&path, Box::new(clock)).unwrap();
    theirs.add_card(deck, card(CardKind::Basic, "a", &[])).unwrap();
    let page = ours.browse_at(&query, 1, 10).unwrap();
    assert_eq!((page.total, page.rows[0].front.as_str()), (Some(2), "m"));
}

#[test]
fn a_position_belongs_to_its_own_kind_of_list() {
    let mut s = shelf();
    for n in 0..5 {
        s.add(&format!("{n}"));
    }
    let plain = BrowseQuery::default();
    let sorted =
        BrowseQuery { sort: Some(CardSort { key: SortKey::Added, reversed: false }), ..plain.clone() };
    let from_plain = s.lib.browse(&plain, None, 2).unwrap().next.unwrap();
    let from_sorted = s.lib.browse(&sorted, None, 2).unwrap().next.unwrap();
    assert!(matches!(s.lib.browse(&sorted, Some(&from_plain), 2), Err(CoreError::BadCursor)));
    assert!(matches!(s.lib.browse(&plain, Some(&from_sorted), 2), Err(CoreError::BadCursor)));
}

#[test]
fn tags_used_are_those_of_the_listed_cards() {
    let mut s = shelf();
    let deck = s.deck;
    let elsewhere = s.lib.create_deck("Elsewhere", None).unwrap();
    let inside = s.lib.create_deck("Inside", None).unwrap();
    s.lib.set_deck(inside, vec![DeckField::Parent(Some(deck))]).unwrap();
    s.lib.add_card(deck, card(CardKind::Basic, "a", &["exam", "Cells"])).unwrap();
    s.lib.add_card(inside, card(CardKind::Basic, "b", &["cells", "bone"])).unwrap();
    let gone = s.lib.add_card(elsewhere, card(CardKind::Basic, "c", &["gone"])).unwrap();
    s.lib.add_card(elsewhere, card(CardKind::Basic, "d", &["zeta"])).unwrap();
    s.lib.delete(kata_core::event::EntityRef::Card(gone)).unwrap();
    assert_eq!(
        s.lib.tags_used(None).unwrap(),
        ["bone", "Cells", "exam", "zeta"],
        "one line whatever the case"
    );
    assert_eq!(s.lib.tags_used(Some(deck)).unwrap(), ["bone", "Cells", "exam"]);
    assert_eq!(s.lib.tags_used(Some(inside)).unwrap(), ["bone", "cells"]);
}

#[test]
fn a_sorted_list_read_again_leaves_out_what_has_come_due_since() {
    let mut s = shelf();
    let ids: Vec<CardId> = (0..4).map(|n| s.add(&format!("q{n}"))).collect();
    for id in &ids {
        s.answer(*id, Grade::Good);
    }
    let query = BrowseQuery {
        sort: Some(CardSort { key: SortKey::Question, reversed: false }),
        ..states(&[CardState::Learning])
    };
    let first = s.lib.browse(&query, None, 2).unwrap();
    assert_eq!((first.total, first.rows.len()), (Some(4), 2));
    // Nothing is written: only the time has moved on.
    s.clock.set(T0 + 400 * DAY_MS);
    let again = s.lib.browse_at(&query, 1, 2).unwrap();
    assert_eq!((again.total, again.rows.len()), (Some(0), 0));
}

#[test]
fn scrolling_on_keeps_to_the_order_it_began_with() {
    let mut s = shelf();
    let ids: Vec<CardId> = (0..4).map(|n| s.add(&format!("q{n}"))).collect();
    for id in &ids {
        s.answer(*id, Grade::Good);
    }
    let query = BrowseQuery {
        sort: Some(CardSort { key: SortKey::Question, reversed: false }),
        ..states(&[CardState::Learning])
    };
    let first = s.lib.browse(&query, None, 2).unwrap();
    s.clock.set(T0 + 400 * DAY_MS);
    let on = s.lib.browse(&query, first.next.as_deref(), 2).unwrap();
    assert_eq!(on.rows.iter().map(|r| r.id).collect::<Vec<_>>(), ids[2..], "no row is skipped");
}
