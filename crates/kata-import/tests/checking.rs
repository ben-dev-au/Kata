// SPDX-License-Identifier: AGPL-3.0-or-later
//! Cards that lack something: each waits to be settled, on its own or with
//! the others of its type that lack the same, and what's settled is kept.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use kata_core::ids::{CardId, DeckId, PromptKey};
use kata_core::model::CardKind;
use kata_core::store::{HeldAnswers, SourceState as Here};
use kata_import::plan::{
    self, Alone, CardState, Choices, DeckRow, FieldText, Fill, Held, ImportPlan, Index, RowChoice, Settle,
    Side, SkipWhy, Stands, Tick, Together, TypeChoice, Waiting, With,
};
use kata_import::text::{self, Role};
use kata_import::{
    MediaEntry, Note, NoteType, Package, SourceCard, SourceKind, SourceReview, SourceState, Template,
};

const NOW: i64 = 1_803_945_600_000;
const BASIC: i64 = 1;
const VOCAB: i64 = 2;
const CLOZE: i64 = 3;
const LEAF: i64 = 4;

fn note_type(name: &str, fields: &[&str], front: &str, back: &str, cloze: bool) -> NoteType {
    NoteType {
        name: name.into(),
        fields: fields.iter().map(ToString::to_string).collect(),
        templates: vec![Template { name: "Card".into(), front: front.into(), back: back.into() }],
        css: String::new(),
        cloze,
    }
}

/// Two decks and four types, one of which shows nothing on its back, and
/// these notes: each its deck, its type and its fields.
fn package(notes: &[(i64, i64, &[&str])]) -> Package {
    let hidden = "{{Header}}<div>{{cloze:Occlusion}}</div>{{Image}}";
    let mut package = Package {
        source: SourceKind::Anki,
        name: "made up".into(),
        decks: [(1, vec!["Words".to_string()]), (2, vec!["Words".to_string(), "Verbs".to_string()])].into(),
        types: [
            (BASIC, note_type("Basic", &["Front", "Back"], "{{Front}}", "{{FrontSide}}<hr>{{Back}}", false)),
            (VOCAB, note_type("Vocab", &["word", "reading", "meaning"], "{{word}}", "{{FrontSide}}", false)),
            (
                CLOZE,
                note_type("Cloze", &["Text", "More"], "{{cloze:Text}}", "{{cloze:Text}}<br>{{More}}", true),
            ),
            (
                LEAF,
                note_type(
                    "Leaves",
                    &["Occlusion", "Image", "Header", "Remarks"],
                    hidden,
                    &format!("{hidden}{{{{Remarks}}}}"),
                    true,
                ),
            ),
        ]
        .into(),
        notes: vec![],
        cards: vec![],
        reviews: vec![],
        media: BTreeMap::from([("leaf.png".into(), MediaEntry { entry: "0".into(), size: 9 })]),
        skipped: vec![],
    };
    for (id, (deck, mid, fields)) in (1..).zip(notes) {
        let fields = fields.iter().map(ToString::to_string).collect();
        package.notes.push(Note {
            id,
            guid: format!("g{id}"),
            mid: *mid,
            modified_s: 5,
            fields,
            tags: vec![],
        });
        let state = SourceState::Review;
        package.cards.push(SourceCard {
            id: id * 10,
            note: id,
            deck: *deck,
            ord: 0,
            state,
            suspended: false,
        });
        let at_ms = 1_700_000_000_000 + id;
        package.reviews.push(SourceReview { card: id * 10, at_ms, grade: 3, duration_ms: 4000, kind: 1 });
    }
    package
}

fn asking() -> Choices {
    Choices { asks: true, ..Choices::default() }
}

fn planned(package: &Package, choices: &Choices) -> ImportPlan {
    plan::build(package, &HashMap::new(), choices.clone(), NOW)
}

/// The front and back of each card that comes in.
fn came(plan: &ImportPlan) -> Vec<(String, String)> {
    plan.cards.iter().map(|c| (c.card.new.front.clone(), c.card.new.back.clone())).collect()
}

/// Each group to check: its type, what it lacks, its cards, and those still asked about.
fn checks(plan: &ImportPlan) -> Vec<(String, SkipWhy, u32, u32)> {
    plan.table.checks(&Choices::default()).into_iter().map(|g| (g.type_id, g.why, g.cards, g.asks)).collect()
}

/// How the card made from the note `id` stands: whether it was settled with others too.
fn stands(plan: &ImportPlan, id: i64) -> Option<(Stands, bool)> {
    let key = format!("anki:g{id}");
    let (_, card) = plan.table.all().find(|(_, card)| card.key == key).unwrap();
    card.check.map(|c| (c.stands, c.together))
}

fn is_ticked(plan: &ImportPlan, id: i64) -> bool {
    let key = format!("anki:g{id}");
    plan.table.all().any(|(_, card)| card.key == key && card.included)
}

fn back(with: With) -> Settle {
    Settle::Keep(Fill { back: Some(with), ..Fill::default() })
}

fn front(with: With) -> Settle {
    Settle::Keep(Fill { front: Some(with), ..Fill::default() })
}

/// A card settled by itself: one given a front lacked that, and any other its back.
fn alone(settle: Settle) -> Alone {
    let is_front = matches!(&settle, Settle::Keep(Fill { front: Some(_), .. }));
    Alone { why: if is_front { SkipWhy::EmptyFront } else { NO_BACK }, settle, held: None }
}

/// These, said one after the other of a group, the first of them `from` places in.
fn said<const N: usize>(from: usize, settles: [Settle; N]) -> Vec<Together> {
    (from..).zip(settles).map(|(at, settle)| Together { at, settle, except: Vec::new() }).collect()
}

fn vocab() -> Package {
    package(&[
        (1, VOCAB, &["uno", "OO-no", "one"]),
        (2, VOCAB, &["ir", "eer", "to go"]),
        (1, VOCAB, &["dos", "dohs", ""]),
        (1, BASIC, &["sol", "sun"]),
    ])
}

fn key(id: i64) -> String {
    format!("anki:g{id}")
}

const NO_BACK: SkipWhy = SkipWhy::EmptyBack;

fn group(mid: i64, why: SkipWhy) -> (String, SkipWhy) {
    (mid.to_string(), why)
}

#[test]
fn a_card_with_no_back_waits_and_every_card_is_counted_once() {
    let plan = planned(&vocab(), &asking());
    assert_eq!(came(&plan), [("sol".into(), "sun".into())]);
    assert_eq!(checks(&plan), [("2".into(), NO_BACK, 3, 3)]);
    assert_eq!(stands(&plan, 1), Some((Stands::Asks, false)));
    assert_eq!(stands(&plan, 4), None);
    assert!(is_ticked(&plan, 1), "one still asked about is not left out");
    assert_eq!(plan.skipped, [(NO_BACK, 3)]);
    let all = &plan.table.rows(&asking(), &plan.collections)[0];
    assert_eq!((all.total, all.cards, all.tick), (4, 1, Tick::On));
}

#[test]
fn with_no_one_to_ask_a_card_with_no_back_comes_in_without() {
    let plan = planned(&vocab(), &Choices::default());
    assert_eq!((plan.cards.len(), checks(&plan)), (4, vec![]));
}

#[test]
fn a_card_with_only_its_extra_to_show_has_an_answer() {
    let mut package = package(&[(1, BASIC, &["sol", "sun"])]);
    let choices = Choices { fields: [("1".into(), vec![Side::Front, Side::Extra])].into(), ..asking() };
    assert_eq!((planned(&package, &choices).cards.len(), checks(&planned(&package, &choices))), (1, vec![]));
    package.notes[0].fields[1] = "[sound:a.mp3]".into();
    assert_eq!(checks(&planned(&package, &choices)), [("1".into(), NO_BACK, 1, 1)], "a sound isn't kept");
}

#[test]
fn a_card_is_settled_with_a_field_with_words_or_left_out() {
    let mut choices = asking();
    choices.settled.insert(key(1), alone(back(With::Field(2))));
    choices.settled.insert(key(2), alone(back(With::Words("a*b* to go".into()))));
    choices.settled.insert(key(3), alone(Settle::Out));
    let plan = planned(&vocab(), &choices);
    let came = came(&plan);
    assert_eq!(came[0], ("uno".into(), "one".into()));
    assert_eq!(came[1], ("ir".into(), "a\\*b\\* to go".into()), "shown as it was written");
    assert_eq!(came.len(), 3);
    assert_eq!(checks(&plan), [("2".into(), NO_BACK, 3, 0)]);
    assert_eq!(
        [1, 2, 3].map(|id| stands(&plan, id).unwrap()),
        [(Stands::Kept, false), (Stands::Kept, false), (Stands::Left, false)]
    );
    assert_eq!([1, 2, 3].map(|id| is_ticked(&plan, id)), [true, true, false]);
    assert_eq!(plan.skipped, [], "one left out was a choice");
}

#[test]
fn a_field_with_nothing_in_it_settles_nothing() {
    let mut choices = asking();
    choices.settled.insert(key(3), alone(back(With::Field(2))));
    choices.settled.insert(key(1), alone(back(With::Field(9))));
    choices.settled.insert(key(2), alone(back(With::Words("  ".into()))));
    let plan = planned(&vocab(), &choices);
    assert_eq!(checks(&plan), [("2".into(), NO_BACK, 3, 3)]);
}

#[test]
fn cards_lacking_the_same_are_settled_together_but_for_those_settled_alone() {
    let mut choices = asking();
    choices.groups.insert(group(VOCAB, NO_BACK), said(0, [back(With::Field(2))]));
    choices.settled.insert(key(2), alone(back(With::Field(1))));
    let plan = planned(&vocab(), &choices);
    assert_eq!(came(&plan)[..2], [("uno".into(), "one".into()), ("ir".into(), "eer".into())]);
    assert_eq!(stands(&plan, 1), Some((Stands::Kept, true)));
    assert_eq!(stands(&plan, 2), Some((Stands::Kept, false)));
    assert_eq!(stands(&plan, 3), Some((Stands::Asks, false)), "it has no meaning to use");

    // The rest, settled after them, leaves those kept as they are.
    choices.groups.insert(group(VOCAB, NO_BACK), said(0, [back(With::Field(2)), Settle::Out]));
    let plan = planned(&vocab(), &choices);
    assert_eq!(
        [1, 2, 3].map(|id| stands(&plan, id).unwrap()),
        [(Stands::Kept, true), (Stands::Kept, false), (Stands::Left, true)]
    );
    choices.groups.insert(group(VOCAB, NO_BACK), said(0, [Settle::Out]));
    let plan = planned(&vocab(), &choices);
    assert_eq!(
        [1, 2, 3].map(|id| stands(&plan, id).unwrap()),
        [(Stands::Left, true), (Stands::Kept, false), (Stands::Left, true)]
    );
    let rows = plan.table.rows(&choices, &plan.collections);
    assert_eq!(rows[0].tick, Tick::Some);
    assert_eq!(rows[0].left, [group(VOCAB, NO_BACK)]);
    assert_eq!(rows[2].left, [], "the only one in Verbs was settled alone");
}

#[test]
fn a_field_chosen_for_the_type_settles_its_cards_and_one_can_be_taken_back_out() {
    let mut choices = asking();
    choices.fields.insert("2".into(), vec![Side::Front, Side::Out, Side::Back]);
    let plan = planned(&vocab(), &choices);
    assert_eq!(checks(&plan), [("2".into(), NO_BACK, 3, 1)], "those settled stay listed");
    assert_eq!(stands(&plan, 1), Some((Stands::Kept, true)));
    choices.settled.insert(key(1), alone(Settle::Asked));
    let plan = planned(&vocab(), &choices);
    assert_eq!(stands(&plan, 1), Some((Stands::Asks, false)));
    assert_eq!(came(&plan)[0], ("ir".into(), "to go".into()));
}

#[test]
fn a_card_settled_alone_keeps_that_whatever_its_type_does() {
    let mut choices = asking();
    choices.settled.insert(key(1), alone(back(With::Words("mine".into()))));
    choices.fields.insert("2".into(), vec![Side::Front, Side::Out, Side::Back]);
    assert_eq!(came(&planned(&vocab(), &choices))[0], ("uno".into(), "mine".into()));
    choices.types.insert("2".into(), TypeChoice { kind: None, out: true });
    let plan = planned(&vocab(), &choices);
    assert_eq!(came(&plan).iter().filter(|(front, _)| front == "uno").count(), 1);
    assert_eq!(stands(&plan, 1), Some((Stands::Kept, false)));
    choices.fields.clear();
    let lacks = |choices: &Choices| {
        let plan = planned(&vocab(), choices);
        plan.types.iter().find(|t| t.id == "2").unwrap().lacks
    };
    assert_eq!(lacks(&choices), None, "nothing to fill in one left out");
    choices.types.clear();
    assert_eq!(lacks(&choices), Some(Side::Back));
}

#[test]
fn a_card_lacking_both_sides_is_asked_about_one_then_the_other() {
    let package = package(&[(1, VOCAB, &["", "OO-no", "one"])]);
    let mut choices = asking();
    assert_eq!(checks(&planned(&package, &choices)), [("2".into(), SkipWhy::EmptyFront, 1, 1)]);
    choices.settled.insert(key(1), alone(front(With::Field(2))));
    assert_eq!(checks(&planned(&package, &choices)), [("2".into(), NO_BACK, 1, 1)]);
    // It shows the one it was given while the other waits.
    let shown = plan::preview(&package, &Index::new(&package), &choices, 0).unwrap();
    assert_eq!((shown.new.front.as_str(), shown.lacks), ("one", Some(NO_BACK)));
    // Or was given it with its type's others.
    let front_given = choices.settled.remove(&key(1)).unwrap().settle;
    choices.groups.insert(("2".into(), SkipWhy::EmptyFront), said(0, [front_given.clone()]));
    let shown = plan::preview(&package, &Index::new(&package), &choices, 0).unwrap();
    assert_eq!((shown.new.front.as_str(), shown.lacks), ("one", Some(NO_BACK)));
    choices.groups.clear();
    choices.settled.insert(key(1), alone(front_given));
    // Its type may give the side it still lacks.
    choices.groups.insert(group(VOCAB, NO_BACK), said(0, [back(With::Field(9)), back(With::Field(1))]));
    assert_eq!(came(&planned(&package, &choices)), [("one".into(), "OO-no".into())]);
    choices.groups.clear();
    let both = Fill { front: Some(With::Field(2)), back: Some(With::Field(1)) };
    choices.settled.insert(key(1), alone(Settle::Keep(both)));
    let plan = planned(&package, &choices);
    assert_eq!(came(&plan), [("one".into(), "OO-no".into())]);
    assert_eq!(checks(&plan), [("2".into(), SkipWhy::EmptyFront, 1, 0)]);
}

/// What the card made from the note `id` was given, while it waits for its other side.
fn given(plan: &ImportPlan, id: i64) -> Option<Fill> {
    let (_, card) = plan.table.all().find(|(_, card)| card.key == key(id)).unwrap();
    card.given.as_deref().cloned()
}

#[test]
fn a_card_waiting_for_one_side_says_what_really_gave_the_other() {
    let package = package(&[(1, VOCAB, &["", "OO-no", "one"])]);
    let mut choices = asking();
    assert_eq!(given(&planned(&package, &choices), 1), None);
    // The first of these has nothing for it.
    choices
        .groups
        .insert(group(VOCAB, SkipWhy::EmptyFront), said(0, [front(With::Field(9)), front(With::Field(2))]));
    let meaning = Fill { front: Some(With::Field(2)), ..Fill::default() };
    assert_eq!(given(&planned(&package, &choices), 1), Some(meaning));
    // Answered by its extra, it takes no back given to its type's others.
    choices.groups = [(group(VOCAB, NO_BACK), said(0, [back(With::Field(1))]))].into();
    choices.fields.insert("2".into(), vec![Side::Front, Side::Out, Side::Extra]);
    let plan = planned(&package, &choices);
    assert_eq!((stands(&plan, 1), given(&plan, 1)), (Some((Stands::Asks, false)), None));
}

#[test]
fn a_card_settled_by_itself_isnt_left_out_with_the_others() {
    let package = package(&[(1, VOCAB, &["", "OO-no", "one"]), (1, VOCAB, &["two", "", "2"])]);
    let mut choices = asking();
    choices.groups.insert(group(VOCAB, NO_BACK), said(0, [Settle::Out]));
    // Given its front since, it is asked about its back.
    choices.settled.insert(key(1), alone(front(With::Field(2))));
    let plan = planned(&package, &choices);
    assert_eq!(
        (stands(&plan, 1), stands(&plan, 2)),
        (Some((Stands::Asks, false)), Some((Stands::Left, true)))
    );
    let checks = plan.table.checks(&choices);
    assert_eq!(
        (checks[0].asks, &checks[0].alone[..]),
        (
            1,
            &[Waiting {
                key: key(1),
                path: vec!["Words".to_string()],
                note: 0,
                given: Some(Box::new(Fill { front: Some(With::Field(2)), back: None }))
            }][..]
        )
    );
    // The same when its front came with its type's others, after they were left out.
    choices.settled.clear();
    choices.groups.insert(group(VOCAB, SkipWhy::EmptyFront), said(1, [front(With::Field(2))]));
    let plan = planned(&package, &choices);
    assert_eq!(
        (stands(&plan, 1), stands(&plan, 2)),
        (Some((Stands::Asks, false)), Some((Stands::Left, true)))
    );
    assert_eq!(plan.table.checks(&choices)[0].alone.len(), 1);
    // Given it before, it was one of those left out.
    choices.groups.insert(group(VOCAB, NO_BACK), said(2, [Settle::Out]));
    let plan = planned(&package, &choices);
    assert_eq!(
        (stands(&plan, 1), stands(&plan, 2)),
        (Some((Stands::Left, true)), Some((Stands::Left, true)))
    );
}

#[test]
fn a_cloze_note_that_hides_nothing_comes_in_as_a_question_once_answered() {
    let package = package(&[(1, CLOZE, &["Who wrote it?", "in 1843"]), (1, CLOZE, &["{{c1::Ada}} did", ""])]);
    let mut choices = asking();
    let plan = planned(&package, &choices);
    assert_eq!((checks(&plan), plan.cards.len()), (vec![("3".into(), SkipWhy::NoCloze, 1, 1)], 1));
    choices.settled.insert(key(1), alone(back(With::Words("Ada".into()))));
    let plan = planned(&package, &choices);
    let card = &plan.cards[0].card;
    assert_eq!((card.new.kind, &*card.new.back, &*card.new.extra), (CardKind::Basic, "Ada", "in 1843"));
    assert_eq!(card.reviews[0].key, PromptKey::Front, "its answers come with it");
}

const LEAF_IMAGE: &str = "<img src=\"leaf.png\">";

#[test]
fn a_picture_whose_hidden_parts_are_lost_comes_in_whole_once_kept() {
    let package = package(&[
        (1, LEAF, &["{{c1::image-occlusion:blob:x=1}}", LEAF_IMAGE, "Which vein?", "The midrib"]),
        (1, LEAF, &["{{c1::image-occlusion:blob:x=1}}", "<img src=\"gone.png\">", "Which?", "None"]),
    ]);
    let mut choices = asking();
    let plan = planned(&package, &choices);
    assert_eq!(checks(&plan), [("4".into(), SkipWhy::ImageOcclusion, 1, 1)]);
    assert_eq!(stands(&plan, 2), None, "a picture the file lacks can't be shown whole");
    choices.settled.insert(key(1), alone(Settle::Keep(Fill::default())));
    let plan = planned(&package, &choices);
    let card = &plan.cards[0].card;
    assert_eq!(card.new.kind, CardKind::Basic);
    assert_eq!(card.new.front, "Which vein?\n\n![](leaf.png)");
    assert_eq!(card.new.back, "The midrib");
    assert_eq!(card.reviews[0].key, PromptKey::Front);
    assert_eq!(plan.cards[0].images, ["leaf.png"]);
    choices.settled.clear();
    choices.groups.insert(group(LEAF, SkipWhy::ImageOcclusion), said(0, [Settle::Keep(Fill::default())]));
    assert_eq!(stands(&planned(&package, &choices), 1), Some((Stands::Kept, true)));
}

#[test]
fn an_unticked_card_is_left_out_and_an_unticked_deck_asks_nothing() {
    let mut choices = asking();
    let out = || RowChoice { include: Some(false), ..RowChoice::default() };
    choices.cards.insert(key(1), out());
    let plan = planned(&vocab(), &choices);
    assert_eq!(stands(&plan, 1), Some((Stands::Left, false)));
    choices.decks.insert(vec!["Words".into()], out());
    assert_eq!(checks(&planned(&vocab(), &choices)), []);
}

#[test]
fn a_card_unticked_in_a_deck_ticked_since_its_type_was_left_out_is_still_listed() {
    let mut choices = asking();
    choices.types.insert("2".into(), TypeChoice { kind: None, out: true });
    choices.cards.insert(key(1), RowChoice { include: Some(false), ..RowChoice::default() });
    assert_eq!(stands(&planned(&vocab(), &choices), 1), None, "its type is out");
    choices.decks.insert(vec![], RowChoice { include: Some(true), ..RowChoice::default() });
    assert_eq!(stands(&planned(&vocab(), &choices), 1), Some((Stands::Left, false)));
}

#[test]
fn a_types_kind_gives_way_to_a_decks_and_a_type_left_out_to_what_is_ticked() {
    let package = package(&[(1, BASIC, &["sol", "sun"]), (2, BASIC, &["ir", "go"])]);
    let verbs = vec!["Words".to_string(), "Verbs".to_string()];
    let mut choices = asking();
    choices.types.insert("1".into(), TypeChoice { kind: Some(CardKind::Typed), out: false });
    choices.decks.insert(verbs.clone(), RowChoice { kind: Some(CardKind::Reversed), ..RowChoice::default() });
    let plan = planned(&package, &choices);
    let kinds: Vec<_> = plan.cards.iter().map(|c| c.card.new.kind).collect();
    assert_eq!(kinds, [CardKind::Typed, CardKind::Reversed]);
    assert_eq!(plan.types[0].kind, CardKind::Typed);

    choices.types.insert("1".into(), TypeChoice { kind: None, out: true });
    let plan = planned(&package, &choices);
    assert_eq!((plan.cards.len(), plan.types[0].out), (0, true));
    assert_eq!(plan.table.rows(&choices, &plan.collections)[0].tick, Tick::Off);
    choices.decks.insert(verbs, RowChoice { include: Some(true), ..RowChoice::default() });
    assert_eq!(came(&planned(&package, &choices)), [("ir".into(), "go".into())]);
}

#[test]
fn a_card_here_is_never_emptied_unasked_and_one_left_as_it_is_isnt_listed() {
    let package = package(&[(1, BASIC, &["sol", ""])]);
    let here = |version| Here {
        card: CardId::new(),
        kind: CardKind::Basic,
        collection: None,
        path: ["Words".to_string()].into(),
        decks: [DeckId::new()].into(),
        version,
        answers_to: 0,
        answered: None,
        shows: None,
        edited_since: false,
        deleted: false,
        tags: vec![],
        asks: vec![],
        undone: HashSet::new(),
        held: HeldAnswers::default(),
    };
    let plan = |version| plan::build(&package, &[(key(1), here(version))].into(), asking(), NOW);
    assert_eq!(checks(&plan(5)), [], "the file hasn't changed it");
    let changed = plan(1);
    assert_eq!(checks(&changed), [("1".into(), NO_BACK, 1, 1)]);
    assert!(changed.cards.iter().all(|c| !c.card.take_fields));
    // One deleted here that would come back is still counted as deleted.
    let deleted = |restore| {
        let choices = Choices { restore, ..asking() };
        let known = [(key(1), Here { deleted: true, ..here(1) })].into();
        plan::build(&package, &known, choices, NOW).again.unwrap().deleted_in_kata
    };
    assert_eq!([deleted(false), deleted(true)], [1, 1]);
    // One written brings its review; one to ask about stays as it is here.
    let stays = |plan: &ImportPlan| {
        let row = &plan.table.rows(&asking(), &plan.collections)[0];
        (row.total, row.cards, row.stays)
    };
    assert_eq!((stays(&plan(5)), stays(&changed)), ((1, 1, 0), (1, 0, 1)));
}

#[test]
fn a_type_says_what_it_lacks_and_a_decks_row_how_many_of_each_it_holds() {
    let plan = planned(&vocab(), &asking());
    let lacks: Vec<_> = plan.types.iter().map(|t| (&*t.name, t.lacks)).collect();
    assert_eq!(lacks, [("Vocab", Some(Side::Back)), ("Basic", None)]);
    let rows = plan.table.rows(&asking(), &plan.collections);
    let held = |at: usize| rows[at].types.iter().map(|t| (&*t.id, t.cards, t.own)).collect::<Vec<_>>();
    assert_eq!(held(1), [("1", 1, 1), ("2", 3, 2)]);
    assert_eq!(held(2), [("2", 1, 1)]);
}

#[test]
fn a_decks_row_counts_the_cards_still_to_check_and_names_the_first() {
    let mut package = package(&[
        (1, BASIC, &["sol", "sun"]),
        (2, VOCAB, &["ir", "eer", ""]),
        (2, BASIC, &["ver", ""]),
        (1, BASIC, &["", "moon"]),
    ]);
    package.decks.insert(3, vec!["Other".to_string()]);
    package.notes.push(Note { id: 9, guid: "g9".into(), ..package.notes[0].clone() });
    package.cards.push(SourceCard { id: 90, note: 9, deck: 3, ..package.cards[0] });
    let (words, verbs) = (vec!["Words".to_string()], vec!["Words".to_string(), "Verbs".to_string()]);
    let asked = |choices: &Choices| {
        let plan = planned(&package, choices);
        let all: u32 = plan.table.checks(choices).iter().map(|g| g.asks).sum();
        let rows = plan.table.rows(choices, &plan.collections);
        assert_eq!(rows[0].asks.as_ref().map_or(0, |a| a.cards), all, "as many as are listed to check");
        let told =
            |row: &DeckRow| row.asks.clone().map(|a| (a.cards, a.first.key, a.first.path, a.first.why));
        rows.iter().map(|row| (row.path.join("/"), told(row))).collect::<Vec<_>>()
    };
    let vocab_first = Some((2, key(2), verbs.clone(), NO_BACK));
    let mut choices = asking();
    assert_eq!(
        asked(&choices),
        [
            (String::new(), Some((3, key(4), words.clone(), SkipWhy::EmptyFront))),
            ("Other".into(), None),
            // Its own before those inside it.
            ("Words".into(), Some((3, key(4), words, SkipWhy::EmptyFront))),
            ("Words/Verbs".into(), vocab_first.clone()),
        ]
    );
    // One settled is no longer counted, kept or left out; nor one of a deck left out.
    choices.settled.insert(key(4), alone(front(With::Words("luna".into()))));
    choices.settled.insert(key(3), alone(Settle::Out));
    let one = Some((1, key(2), verbs.clone(), NO_BACK));
    assert_eq!(asked(&choices)[2..], [("Words".into(), one.clone()), ("Words/Verbs".into(), one)]);
    choices.decks.insert(verbs, RowChoice { include: Some(false), ..RowChoice::default() });
    assert!(asked(&choices).iter().all(|(_, told)| told.is_none()));
    // With no one to ask, none waits.
    assert!(asked(&Choices::default()).iter().all(|(_, told)| told.is_none()));
}

#[test]
fn a_preview_shows_what_a_card_has_so_far_and_what_it_lacks() {
    let package = vocab();
    let index = Index::new(&package);
    let seen = |choices: &Choices, at| plan::preview(&package, &index, choices, at).unwrap();
    let found = seen(&asking(), 0);
    assert_eq!((&*found.new.front, &*found.new.back, found.lacks), ("uno", "", Some(NO_BACK)));
    let mut choices = asking();
    choices.settled.insert(key(1), alone(back(With::Field(2))));
    let found = seen(&choices, 0);
    assert_eq!((&*found.new.back, found.lacks), ("one", None));
    choices.settled.insert(key(1), alone(Settle::Out));
    assert_eq!(seen(&choices, 0).lacks, Some(NO_BACK), "one left out shows as it was");
}

#[test]
fn a_row_of_text_that_lacks_a_side_is_asked_about_too() {
    let read = text::read(b"sol\tsun\t\nluna\t\tmoon\nmar\t\tsea\n", "words.tsv");
    let roles = [Role::Front, Role::Back, Role::Skip];
    let planned = |choices: &Choices| {
        plan::build_text(&read, &roles, CardKind::Basic, &HashMap::new(), choices.clone())
    };
    let mut choices = asking();
    let plan = planned(&choices);
    assert_eq!((checks(&plan), plan.cards.len()), (vec![(String::new(), NO_BACK, 2, 2)], 1));
    let key = plan.table.cards(&["words".to_string()])[1].key.clone();
    choices.settled.insert(key.clone(), alone(back(With::Field(2))));
    let plan = planned(&choices);
    assert_eq!(came(&plan)[1], ("luna".into(), "moon".into()));
    let seen = plan::preview_text(&read, &roles, CardKind::Basic, &choices, 1, &key).unwrap();
    assert_eq!((&*seen.new.back, seen.lacks), ("moon", None));
    choices.groups.insert((String::new(), NO_BACK), said(0, [Settle::Out]));
    let plan = planned(&choices);
    assert_eq!((plan.cards.len(), checks(&plan)[0].3), (2, 0));
    assert_eq!(plan.table.cards(&["words".to_string()])[2].state, CardState::New);
}

#[test]
fn a_typed_row_whose_cloze_hides_a_blank_answers_with_the_words_it_is_given() {
    let read = text::read(b"x {{c1:: }} y\t\n", "words.tsv");
    let roles = [Role::Front, Role::Back];
    let planned = |choices: &Choices| {
        plan::build_text(&read, &roles, CardKind::Basic, &HashMap::new(), choices.clone())
    };
    let mut choices = asking();
    choices.decks.insert(vec![], RowChoice { kind: Some(CardKind::Typed), ..RowChoice::default() });
    let plan = planned(&choices);
    assert_eq!((checks(&plan), plan.cards.len()), (vec![(String::new(), NO_BACK, 1, 1)], 0));
    let key = plan.table.cards(&["words".to_string()])[0].key.clone();
    choices.settled.insert(key.clone(), alone(back(With::Words("mine".into()))));
    let plan = planned(&choices);
    assert_eq!(came(&plan), [("x […] y".into(), "mine".into())]);
    let seen = plan::preview_text(&read, &roles, CardKind::Basic, &choices, 0, &key).unwrap();
    assert_eq!((seen.new.kind, seen.lacks), (CardKind::Typed, None));
}

#[test]
fn a_row_given_one_side_shows_it_while_the_other_waits() {
    let read = text::read(b"\t\tsun\tsol\n", "words.tsv");
    let roles = [Role::Front, Role::Back, Role::Skip, Role::Skip];
    let mut choices = asking();
    let plan = plan::build_text(&read, &roles, CardKind::Basic, &HashMap::new(), choices.clone());
    let key = plan.table.cards(&["words".to_string()])[0].key.clone();
    choices.settled.insert(key.clone(), alone(front(With::Field(2))));
    let seen = plan::preview_text(&read, &roles, CardKind::Basic, &choices, 0, &key).unwrap();
    assert_eq!((&*seen.new.front, seen.lacks), ("sun", Some(NO_BACK)));
}

#[test]
fn a_column_of_tags_given_to_a_side_is_no_tags_of_its_row() {
    let read = text::read(b"sol\tsun\tsky\nluna\t\tmoon\n", "words.tsv");
    let roles = [Role::Front, Role::Back, Role::Tags];
    let deck = ["words".to_string()];
    let planned = |choices: &Choices| {
        plan::build_text(&read, &roles, CardKind::Basic, &HashMap::new(), choices.clone())
    };
    let tags = |choices: &Choices| {
        let tags = planned(choices).table.tags(choices, &deck);
        tags.into_iter().map(|t| t.name).collect::<BTreeSet<_>>()
    };
    let mut choices = asking();
    assert_eq!(tags(&choices), ["moon".into(), "sky".into()].into());
    let luna = planned(&choices).table.cards(&deck)[1].key.clone();
    choices.settled.insert(luna, alone(back(With::Field(2))));
    assert_eq!(tags(&choices), ["sky".into()].into());
}

#[test]
fn a_cards_fields_are_read_as_words_to_choose_between() {
    let package = package(&[
        (1, LEAF, &["{{c1::image-occlusion:blob:x=1}}", LEAF_IMAGE, "<b>Which</b> vein?", ""]),
        (1, CLOZE, &["{{c1::Ada}} wrote<br>it", "[sound:a.mp3]"]),
    ]);
    let index = Index::new(&package);
    let read = |at| plan::note_fields(&package, &index, at);
    let texts = |at| read(at).into_iter().map(|f| (f.text, f.held != Held::Nothing)).collect::<Vec<_>>();
    assert_eq!(texts(0)[2..], [("Which vein?".into(), true), (String::new(), false)]);
    assert_eq!(read(0)[1].picture.as_deref(), Some("leaf.png"));
    assert_eq!(read(0)[0], FieldText::default(), "shapes are no words");
    assert_eq!(texts(1), [("[…] wrote\nit".into(), true), (String::new(), false)]);
    let leaves = &planned(&package, &asking()).types.into_iter().find(|t| t.name == "Leaves").unwrap();
    assert_eq!(leaves.shapes, Some(0));
}

#[test]
fn a_card_settled_alone_keeps_that_though_a_kind_chosen_since_completes_it() {
    let package =
        package(&[(1, CLOZE, &["Who wrote it?", "in 1843"]), (1, CLOZE, &["{{c1::Ada}} wrote it", ""])]);
    let mut choices = asking();
    choices.types.insert("3".into(), TypeChoice { kind: Some(CardKind::Basic), out: false });
    assert_eq!(planned(&package, &choices).cards.len(), 2, "made a question, it lacks nothing");
    let settle = |settle| Alone { why: SkipWhy::NoCloze, settle, held: None };
    choices.settled.insert(key(1), settle(Settle::Out));
    let plan = planned(&package, &choices);
    assert_eq!((plan.cards.len(), stands(&plan, 1)), (1, Some((Stands::Left, false))));
    choices.settled.insert(key(1), settle(back(With::Words("Ada".into()))));
    let plan = planned(&package, &choices);
    assert_eq!(plan.cards[0].card.new.back, "Ada");
    assert_eq!(stands(&plan, 1), Some((Stands::Kept, false)));
    assert_eq!(stands(&plan, 2), None, "one never settled isn't listed");
    // Asked about again, it has all it needs.
    choices.settled.insert(key(1), settle(Settle::Asked));
    let plan = planned(&package, &choices);
    assert_eq!((plan.cards.len(), stands(&plan, 1)), (2, None));
}

#[test]
fn a_row_settled_alone_keeps_that_though_a_column_chosen_since_completes_it() {
    let read = text::read(b"q\tanswer\n", "words.tsv");
    let planned = |roles: &[Role], choices: &Choices| {
        plan::build_text(&read, roles, CardKind::Basic, &HashMap::new(), choices.clone())
    };
    let (without, with) = ([Role::Front, Role::Skip], [Role::Front, Role::Back]);
    let mut choices = asking();
    let key = planned(&without, &choices).table.cards(&["words".to_string()])[0].key.clone();
    for (settle, comes) in [
        (Settle::Out, vec![]),
        (back(With::Words("my answer".into())), vec![("q".to_string(), "my answer".to_string())]),
    ] {
        choices.settled.insert(key.clone(), alone(settle));
        assert_eq!(came(&planned(&without, &choices)), comes);
        assert_eq!(came(&planned(&with, &choices)), comes);
    }
}

#[test]
fn a_deck_ticked_since_is_asked_about_and_the_others_stay_left_out() {
    let package = vocab();
    let verbs = vec!["Words".to_string(), "Verbs".to_string()];
    let mut choices = asking();
    choices.groups.insert(group(VOCAB, NO_BACK), said(0, [Settle::Out]));
    let standing = |choices: &Choices| {
        let plan = planned(&package, choices);
        [1, 2, 3].map(|id| stands(&plan, id).unwrap().0)
    };
    assert_eq!(standing(&choices), [Stands::Left; 3]);
    let except = |choices: &mut Choices, deck: &[String]| {
        choices.groups.get_mut(&group(VOCAB, NO_BACK)).unwrap()[0].except = vec![deck.to_vec()];
    };
    except(&mut choices, &verbs);
    assert_eq!(standing(&choices), [Stands::Left, Stands::Asks, Stands::Left]);
    // The decks inside one go with it.
    except(&mut choices, &verbs[..1]);
    assert_eq!(standing(&choices), [Stands::Asks; 3]);
    // What is said of them after reaches them.
    except(&mut choices, &verbs);
    let after = said(1, [back(With::Field(1))]);
    choices.groups.get_mut(&group(VOCAB, NO_BACK)).unwrap().extend(after);
    assert_eq!(standing(&choices), [Stands::Left, Stands::Kept, Stands::Left]);
}

#[test]
fn a_picture_a_chosen_field_shows_that_the_file_lacks_is_said() {
    let read = text::read(b"q\t\tanswer<img src=\"gone.png\">\n", "words.tsv");
    let roles = [Role::Front, Role::Back, Role::Skip];
    let mut choices = asking();
    let planned = |choices: &Choices| {
        plan::build_text(&read, &roles, CardKind::Basic, &HashMap::new(), choices.clone())
    };
    let key = planned(&choices).table.cards(&["words".to_string()])[0].key.clone();
    choices.settled.insert(key.clone(), alone(back(With::Field(2))));
    assert_eq!(planned(&choices).content.missing, ["gone.png"]);
    // Written over, a cell's picture isn't one the card misses.
    choices.settled.insert(key, alone(back(With::Words("mine".into()))));
    assert_eq!(planned(&choices).content.missing, [""; 0]);
}

#[test]
fn a_row_whose_cloze_hides_nothing_is_a_question_once_answered() {
    let read = text::read(b"{{c0::x}} is numbered 0\t\ty\n{{c1::sol}} shines\t\tz\n", "words.tsv");
    let roles = [Role::Front, Role::Back, Role::Skip];
    let mut choices = asking();
    let planned = |choices: &Choices| {
        plan::build_text(&read, &roles, CardKind::Basic, &HashMap::new(), choices.clone())
    };
    let plan = planned(&choices);
    assert_eq!(checks(&plan), [(String::new(), SkipWhy::NoCloze, 1, 1)]);
    let keys: Vec<_> = plan.table.cards(&["words".to_string()]).iter().map(|c| c.key.clone()).collect();
    for key in keys {
        choices.settled.insert(key, alone(back(With::Field(2))));
    }
    let kinds: Vec<_> =
        planned(&choices).cards.iter().map(|c| (c.card.new.kind, c.card.new.back.clone())).collect();
    assert_eq!(kinds[0], (CardKind::Basic, "y".into()));
    assert_eq!(kinds[1].0, CardKind::Cloze, "one that hides something stays so");
}

#[test]
fn a_row_settled_alone_is_still_the_same_as_one_like_it() {
    let read = text::read(b"uno\tone\nuno\tone\ndos\ttwo\n", "words.tsv");
    let planned = |roles: &[Role], choices: &Choices| {
        plan::build_text(&read, roles, CardKind::Basic, &HashMap::new(), choices.clone())
    };
    let pair = |front: &str, back: &str| (front.to_string(), back.to_string());
    let (without, with) = ([Role::Front, Role::Skip], [Role::Front, Role::Back]);
    let mut choices = asking();
    let key = planned(&without, &choices).table.cards(&["words".to_string()])[0].key.clone();
    choices.settled.insert(key.clone(), alone(Settle::Out));
    assert_eq!(came(&planned(&with, &choices)), [pair("dos", "two")]);
    // Nor does what the others are given make them two.
    choices.groups.insert((String::new(), NO_BACK), said(0, [back(With::Words("all".into()))]));
    assert_eq!(came(&planned(&without, &choices)), [pair("dos", "all")]);
    choices.settled.insert(key, alone(back(With::Words("mine".into()))));
    assert_eq!(came(&planned(&without, &choices)), [pair("uno", "mine"), pair("dos", "all")]);
    assert_eq!(came(&planned(&with, &choices)), [pair("uno", "mine"), pair("dos", "two")]);
}

#[test]
fn rows_given_the_same_words_by_themselves_are_one_card() {
    let read = text::read(b"uno\t\tn1\nuno\t\tn2\n", "words.tsv");
    let roles = [Role::Front, Role::Back, Role::Skip];
    let planned = |choices: &Choices| {
        plan::build_text(&read, &roles, CardKind::Basic, &HashMap::new(), choices.clone())
    };
    let mut choices = asking();
    for card in planned(&choices).table.cards(&["words".to_string()]) {
        choices.settled.insert(card.key.clone(), alone(back(With::Words("mine".into()))));
    }
    assert_eq!(came(&planned(&choices)), pairs(&[("uno", "mine")]));
}

#[test]
fn a_card_left_out_that_lacks_nothing_now_is_shown_whole() {
    let read = text::read(b"uno\tone\n", "words.tsv");
    let mut choices = asking();
    let roles = [Role::Front, Role::Back];
    let plan = plan::build_text(&read, &roles, CardKind::Basic, &HashMap::new(), choices.clone());
    let row = plan.table.cards(&["words".to_string()])[0].key.clone();
    choices.settled.insert(row.clone(), alone(Settle::Out));
    let shown = plan::preview_text(&read, &roles, CardKind::Basic, &choices, 0, &row).unwrap();
    assert_eq!((&*shown.new.back, shown.lacks), ("one", None));
    let package = package(&[(1, BASIC, &["sol", "sun"]), (1, BASIC, &["luna", ""])]);
    choices.settled.insert(key(1), alone(Settle::Out));
    choices.settled.insert(key(2), alone(Settle::Out));
    let seen = |at| plan::preview(&package, &Index::new(&package), &choices, at).unwrap();
    assert_eq!((&*seen(0).new.back, seen(0).lacks), ("sun", None));
    assert_eq!(seen(1).lacks, Some(NO_BACK));
}

#[test]
fn a_field_chosen_for_one_side_isnt_given_the_other_with_the_rest() {
    let package = package(&[(1, VOCAB, &["", "OO-no", "one", ""]), (1, VOCAB, &["dos", "dohs", "", ""])]);
    let mut choices = asking();
    choices.groups.insert(group(VOCAB, NO_BACK), said(0, [back(With::Field(1))]));
    choices.settled.insert(key(1), alone(front(With::Field(1))));
    let plan = planned(&package, &choices);
    // It has its front, and waits for a back of its own.
    let (_, card) = plan.table.all().find(|(_, card)| card.key == key(1)).unwrap();
    assert_eq!(card.check.map(|c| (c.why, c.stands)), Some((NO_BACK, Stands::Asks)));
    assert_eq!(card.given.as_deref(), Some(&Fill { front: Some(With::Field(1)), back: None }));
}

#[test]
fn a_cloze_that_hides_nothing_given_an_empty_field_still_hides_nothing() {
    let read = text::read(b"{{c0::x}} is numbered 0\t\ty\n{{c0::y}} too\t\t\n", "words.tsv");
    let roles = [Role::Front, Role::Back, Role::Skip];
    let mut choices = asking();
    choices.groups.insert((String::new(), SkipWhy::NoCloze), said(0, [back(With::Field(2))]));
    let plan = plan::build_text(&read, &roles, CardKind::Basic, &HashMap::new(), choices.clone());
    assert_eq!(checks(&plan), [(String::new(), SkipWhy::NoCloze, 2, 1)]);
    let package = package(&[(1, CLOZE, &["who?", "Ada"]), (1, CLOZE, &["when?", ""])]);
    choices.groups.insert(group(CLOZE, SkipWhy::NoCloze), said(0, [back(With::Field(1))]));
    assert_eq!(checks(&planned(&package, &choices)), [("3".into(), SkipWhy::NoCloze, 2, 1)]);
}

/// `before` settled, each card's fields told as the page tells them, and what
/// comes in of `after`, the same notes changed since.
fn after_mending(mid: i64, before: &[&[&str]], after: &[&[&str]], choices: &mut Choices) -> ImportPlan {
    let file = |notes: &[&[&str]]| package(&notes.iter().map(|fields| (1, mid, *fields)).collect::<Vec<_>>());
    let (was, now) = (file(before), file(after));
    let index = Index::new(&was);
    for at in 0..before.len() {
        let held = plan::note_fields(&was, &index, at).iter().map(|field| field.held).collect();
        if let Some(alone) = choices.settled.get_mut(&key(i64::try_from(at).unwrap() + 1)) {
            alone.held = Some(held);
        }
    }
    planned(&now, choices)
}

fn pairs(of: &[(&str, &str)]) -> Vec<(String, String)> {
    of.iter().map(|(front, back)| ((*front).to_string(), (*back).to_string())).collect()
}

#[test]
fn a_card_mended_in_its_file_since_is_held_to_nothing_it_lacks_no_more() {
    let mut choices = asking();
    choices.settled.insert(key(1), alone(Settle::Out));
    choices.settled.insert(key(2), alone(back(With::Words("mine".into()))));
    choices.settled.insert(key(3), alone(back(With::Words("own".into()))));
    let before: [&[&str]; 3] = [&["sol", ""], &["luna", ""], &["mar", ""]];
    // One reworded that still lacks its back keeps what it was given.
    let after: [&[&str]; 3] = [&["sol", "sun"], &["luna", "moon"], &["mare", ""]];
    let plan = after_mending(BASIC, &before, &after, &mut choices);
    assert_eq!(came(&plan), pairs(&[("sol", "sun"), ("luna", "moon"), ("mare", "own")]));
}

#[test]
fn a_card_mended_where_its_types_back_was_chosen_comes_in_with_it() {
    let before: [&[&str]; 2] = [&["uno", "OO-no", "one"], &["dos", "dohs", ""]];
    let after: [&[&str]; 2] = [&["uno", "OO-no", "one"], &["dos", "dohs", "two"]];
    let reworded: [&[&str]; 2] = [&["uno", "OO-no", "one"], &["dos!", "dohs", ""]];
    for settle in [Settle::Out, back(With::Words("mine".into()))] {
        for is_grouped in [false, true] {
            let mut choices = asking();
            if is_grouped {
                choices.groups.insert(group(VOCAB, NO_BACK), said(0, [back(With::Field(2))]));
            } else {
                choices.fields.insert("2".into(), vec![Side::Front, Side::Out, Side::Back]);
            }
            choices.settled.insert(key(2), alone(settle.clone()));
            let plan = after_mending(VOCAB, &before, &after, &mut choices);
            assert_eq!(came(&plan), pairs(&[("uno", "one"), ("dos", "two")]), "{settle:?} {is_grouped}");
            let plan = after_mending(VOCAB, &before, &reworded, &mut choices);
            let own: &[_] = if settle == Settle::Out { &[] } else { &[("dos!", "mine")] };
            assert_eq!(came(&plan), pairs(&[&[("uno", "one")], own].concat()));
        }
    }
}

#[test]
fn a_card_mended_in_part_keeps_what_it_was_given_for_the_rest() {
    let mut choices = asking();
    let words = |words: &str| Some(With::Words(words.into()));
    let both = Settle::Keep(Fill { front: words("my front"), back: words("my back") });
    for n in [1, 2] {
        choices.settled.insert(key(n), alone(both.clone()));
        choices.settled.get_mut(&key(n)).unwrap().why = SkipWhy::EmptyFront;
    }
    let plan = after_mending(BASIC, &[&["", ""], &["", ""]], &[&["front", ""], &["", "back"]], &mut choices);
    assert_eq!(came(&plan), pairs(&[("front", "my back"), ("my front", "back")]));
}

#[test]
fn a_side_a_chosen_field_fills_since_isnt_given_the_words_written_for_it() {
    let words = |words: &str| Some(With::Words(words.into()));
    for has_group_back in [false, true] {
        let mut choices = asking();
        choices.fields.insert("1".into(), vec![Side::Front, Side::Back]);
        choices.groups.insert(group(BASIC, SkipWhy::EmptyFront), said(0, [front(With::Field(1))]));
        if has_group_back {
            choices.groups.insert(group(BASIC, NO_BACK), said(1, [back(With::Words("for all".into()))]));
        }
        let both = Settle::Keep(Fill { front: words("my front"), back: words("my back") });
        choices.settled.insert(key(1), Alone { why: SkipWhy::EmptyFront, ..alone(both) });
        let plan = after_mending(BASIC, &[&["", ""]], &[&["", "a question"]], &mut choices);
        assert_eq!(came(&plan), pairs(&[("a question", "my back")]), "{has_group_back}");
    }
}

#[test]
fn a_field_its_type_gained_since_mends_a_card() {
    let mut choices = asking();
    choices.settled.insert(key(1), Alone { held: Some(vec![Held::Words]), ..alone(Settle::Out) });
    let plan = planned(&package(&[(1, BASIC, &["sol", "sun"])]), &choices);
    assert_eq!(came(&plan), pairs(&[("sol", "sun")]));
}

#[test]
fn a_card_that_became_a_cloze_since_is_held_to_nothing() {
    for settle in [Settle::Out, back(With::Words("mine".into()))] {
        let mut choices = asking();
        choices
            .settled
            .insert(key(1), Alone { held: Some(vec![Held::Words, Held::Nothing]), ..alone(settle) });
        let plan = planned(&package(&[(1, CLOZE, &["{{c1::Ada}} wrote it", ""])]), &choices);
        assert_eq!(came(&plan), pairs(&[("{{c1::Ada}} wrote it", "")]));
    }
}

#[test]
fn a_cloze_settled_while_its_front_was_elsewhere_keeps_that_once_it_is_back() {
    let note: [&[&str]; 1] = [&["{{c1::Ada}} wrote it", "x"]];
    let mut choices = asking();
    choices.settled.insert(key(1), Alone { why: SkipWhy::NoCloze, ..alone(Settle::Out) });
    assert_eq!(after_mending(CLOZE, &note, &note, &mut choices).cards.len(), 0);
}

#[test]
fn a_card_still_lacking_the_side_it_was_given_keeps_that_while_asked_for_its_other() {
    let mut choices = asking();
    choices.settled.insert(key(1), alone(back(With::Words("mine".into()))));
    let plan = after_mending(VOCAB, &[&["sol", "", ""]], &[&["", "x", ""]], &mut choices);
    let card = &plan.table.cards(&["Words".to_string()])[0];
    assert_eq!(card.check.map(|c| (c.why, c.stands)), Some((SkipWhy::EmptyFront, Stands::Asks)));
    assert_eq!(card.given.as_deref(), Some(&Fill { back: Some(With::Words("mine".into())), front: None }));
    // Left out for that side, it stays so.
    choices.settled.insert(key(1), alone(Settle::Out));
    let plan = after_mending(VOCAB, &[&["sol", "", ""]], &[&["", "x", ""]], &mut choices);
    assert_eq!(plan.table.checks(&choices).iter().map(|g| g.asks).sum::<u32>(), 0);
}

#[test]
fn a_cloze_left_out_that_still_has_no_back_stays_out_as_another_kind() {
    let mut choices = asking();
    choices.types.insert("3".into(), TypeChoice { kind: Some(CardKind::Basic), out: false });
    choices.groups.insert(group(CLOZE, NO_BACK), said(0, [back(With::Words("for all".into()))]));
    choices.settled.insert(key(1), Alone { why: SkipWhy::NoCloze, ..alone(Settle::Out) });
    let held = Some(vec![Held::Words, Held::Nothing, Held::Nothing]);
    choices.settled.get_mut(&key(1)).unwrap().held = held;
    let plan = planned(&package(&[(1, CLOZE, &["Ada wrote it", "", "a remark"])]), &choices);
    assert_eq!(came(&plan), []);
}

#[test]
fn a_cloze_closed_since_is_held_to_nothing() {
    let mut choices = asking();
    choices.settled.insert(key(1), Alone { why: SkipWhy::NoCloze, ..alone(Settle::Out) });
    let plan =
        after_mending(CLOZE, &[&["{{c1::Ada} wrote it", ""]], &[&["{{c1::Ada}} wrote it", ""]], &mut choices);
    assert_eq!(came(&plan), pairs(&[("{{c1::Ada}} wrote it", "")]));
}

#[test]
fn a_cloze_that_hides_nothing_yet_is_no_mending() {
    let mut choices = asking();
    choices.types.insert("3".into(), TypeChoice { kind: Some(CardKind::Basic), out: false });
    choices.settled.insert(key(1), Alone { why: SkipWhy::NoCloze, ..alone(Settle::Out) });
    // Numbered nought, or never closed.
    for front in ["{{c0::Ada}} wrote it", "{{c1::Ada} wrote it"] {
        let note: [&[&str]; 1] = [&[front, "x"]];
        assert_eq!(after_mending(CLOZE, &note, &note, &mut choices).cards.len(), 0, "{front}");
    }
}

#[test]
fn a_card_left_out_for_its_back_is_asked_about_once_it_lacks_only_its_front() {
    let mut choices = asking();
    choices.settled.insert(key(1), alone(Settle::Out));
    choices.settled.insert(key(2), alone(back(With::Words("mine".into()))));
    let plan =
        after_mending(BASIC, &[&["sol", ""], &["mar", ""]], &[&["", "sun"], &["mar", ""]], &mut choices);
    assert_eq!(stands(&plan, 1), Some((Stands::Asks, false)));
    assert_eq!(checks(&plan)[0].1, SkipWhy::EmptyFront);
}

#[test]
fn a_cloze_that_hides_something_since_is_held_to_nothing() {
    let mut choices = asking();
    choices.types.insert("3".into(), TypeChoice { kind: Some(CardKind::Basic), out: false });
    choices.settled.insert(key(1), Alone { why: SkipWhy::NoCloze, ..alone(Settle::Out) });
    let plan =
        after_mending(CLOZE, &[&["Ada wrote it", "x"]], &[&["{{c1::Ada}} wrote it", "x"]], &mut choices);
    assert_eq!(plan.cards.len(), 1);
}

#[test]
fn a_card_asked_about_again_shows_what_it_lacks_as_things_are_chosen() {
    let package = package(&[(1, BASIC, &["sol", "sun"]), (1, BASIC, &["luna", "moon"])]);
    let mut choices = asking();
    choices.fields.insert("1".into(), vec![Side::Front, Side::Out]);
    choices.settled.insert(key(1), alone(Settle::Asked));
    assert_eq!(stands(&planned(&package, &choices), 1), Some((Stands::Asks, false)));
    let shown = plan::preview(&package, &Index::new(&package), &choices, 0).unwrap();
    assert_eq!((shown.new.back.as_str(), shown.lacks), ("", Some(NO_BACK)));
}
