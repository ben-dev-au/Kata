// SPDX-License-Identifier: AGPL-3.0-or-later
//! Each card's rendered HTML, cached beside it and redone when it changes.

mod common;

use std::path::Path;
use std::time::{Duration, Instant};

use common::{
    T0, UNDO_V4, UNDO_V5, UNDO_V6, UNDO_V7, UNDO_V8, UNDO_V9, UNDO_V10, UNDO_V11, UNDO_V12, UNDO_V13,
    UNDO_V14, card, device_at, send,
};
use kata_core::clock::ManualClock;
use kata_core::event::CardField;
use kata_core::model::CardKind;
use kata_core::store::{FieldReport, Library, RenderLog, RenderedField, SCHEMA_VERSION, Scope};
use kata_render::Fallback;
use rusqlite::Connection;

fn open(path: &Path) -> Library {
    Library::open(path, Box::new(ManualClock::new(T0))).unwrap()
}

/// Runs SQL on the library file directly, the way an older or broken copy
/// might have left it.
fn raw(path: &Path, sql: &str) {
    Connection::open(path).unwrap().execute_batch(sql).unwrap();
}

#[test]
fn added_card_has_html() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("D", None).unwrap();
    let mut new = card(CardKind::MultipleChoice, "What is **bold**?");
    new.back = "`code`".into();
    new.extra = "An *aside*".into();
    let id = lib.add_card(deck, new).unwrap();
    lib.edit_card(id, vec![CardField::Choices(vec!["*one*".into(), "two".into()])]).unwrap();
    let detail = lib.card(id).unwrap().unwrap();
    assert_eq!(detail.front_html, "<p>What is <strong>bold</strong>?</p>\n");
    assert_eq!(detail.back_html, "<p><code>code</code></p>\n");
    assert_eq!(detail.extra_html, "<p>An <em>aside</em></p>\n");
    assert_eq!(detail.choices_html, ["<p><em>one</em></p>\n", "<p>two</p>\n"]);
    let view = lib.next_prompt(Scope::All).unwrap().unwrap();
    assert_eq!(view.front_html, detail.front_html);
    assert_eq!(view.choices_html, detail.choices_html);
}

#[test]
fn edit_re_renders() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic, "old")).unwrap();
    lib.edit_card(id, vec![CardField::Front("*new*".into())]).unwrap();
    assert_eq!(lib.card(id).unwrap().unwrap().front_html, "<p><em>new</em></p>\n");
}

#[test]
fn remote_edit_re_renders() {
    let (mut a, _) = device_at(T0);
    let (mut b, _) = device_at(T0);
    let deck = a.create_deck("D", None).unwrap();
    let id = a.add_card(deck, card(CardKind::Basic, "old")).unwrap();
    send(&a, &mut b);
    a.edit_card(id, vec![CardField::Front("**new**".into())]).unwrap();
    send(&a, &mut b);
    assert_eq!(b.card(id).unwrap().unwrap().front_html, "<p><strong>new</strong></p>\n");
    assert_eq!(b.stale_renders().unwrap(), 0, "rendered when applied, not on read");
}

#[test]
fn cloze_card_html_marks_clozes() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Cloze, "The {{c1::sun}} is hot.")).unwrap();
    let detail = lib.card(id).unwrap().unwrap();
    assert!(
        detail.front_html.contains(r#"<span class="kata-cloze" data-cloze="1" data-first="">sun</span>"#)
    );
    assert_eq!(detail.unhideable_clozes, []);
}

#[test]
fn basic_card_shows_cloze_syntax() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic, "The {{c1::sun}} is hot.")).unwrap();
    let detail = lib.card(id).unwrap().unwrap();
    assert_eq!(detail.front_html, "<p>The {{c1::sun}} is hot.</p>\n");
}

#[test]
fn changing_kind_re_renders() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic, "The {{c1::sun}}")).unwrap();
    lib.edit_card(id, vec![CardField::Kind(CardKind::Cloze)]).unwrap();
    assert!(lib.card(id).unwrap().unwrap().front_html.contains("kata-cloze"));
}

#[test]
fn clozes_that_cannot_be_hidden_are_listed() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Cloze, "![{{c2::cat}}](cat.png) {{c1::dog}}")).unwrap();
    let detail = lib.card(id).unwrap().unwrap();
    assert_eq!(detail.unhideable_clozes, [std::num::NonZeroU16::new(2).unwrap()]);
}

#[test]
fn version_one_file_opens_and_renders_on_the_fly() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let id = {
        let mut lib = open(&path);
        let deck = lib.create_deck("D", None).unwrap();
        lib.add_card(deck, card(CardKind::Basic, "*hi*")).unwrap()
    };
    // What a Phase 1 build left: no rendered table, schema version 1.
    raw(
        &path,
        &format!(
            "{UNDO_V14} {UNDO_V13} {UNDO_V12} {UNDO_V11} {UNDO_V10} {UNDO_V9} {UNDO_V8} {UNDO_V7} {UNDO_V6} {UNDO_V5} {UNDO_V4} DROP TABLE rendered; DROP TABLE sync_counts; PRAGMA user_version = 1;"
        ),
    );
    let lib = open(&path);
    assert_eq!(lib.card(id).unwrap().unwrap().front_html, "<p><em>hi</em></p>\n");
    assert_eq!(lib.stale_renders().unwrap(), 1, "read on the fly, not stored");
    let version: u32 =
        Connection::open(&path).unwrap().pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
    assert_eq!(version, SCHEMA_VERSION);
}

#[test]
fn stale_cards_re_render_in_batches() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    {
        let mut lib = open(&path);
        let deck = lib.create_deck("D", None).unwrap();
        let cards = (0..150).map(|i| card(CardKind::Basic, &format!("card {i}"))).collect();
        lib.add_cards(deck, cards).unwrap();
        while lib.rerender(64).unwrap() > 0 {}
        assert_eq!(lib.stale_renders().unwrap(), 0);
    }
    raw(&path, "UPDATE rendered SET version = 0;");
    let mut lib = open(&path);
    assert_eq!(lib.stale_renders().unwrap(), 150);
    assert_eq!(lib.rerender(100).unwrap(), 100);
    assert_eq!(lib.stale_renders().unwrap(), 50);
    assert_eq!(lib.rerender(100).unwrap(), 50);
    assert_eq!(lib.rerender(100).unwrap(), 0);
}

#[test]
fn rendered_is_not_shared() {
    let dir = tempfile::tempdir().unwrap();
    let (pa, pb) = (dir.path().join("a.kata"), dir.path().join("b.kata"));
    let mut a = open(&pa);
    let mut b = open(&pb);
    let deck = a.create_deck("D", None).unwrap();
    a.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    send(&a, &mut b);
    raw(&pb, "UPDATE rendered SET front = 'something else', version = 0;");
    assert_eq!(a.snapshot().unwrap(), b.snapshot().unwrap());
}

#[test]
fn rebuild_leaves_every_card_to_render_in_batches() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic, "*x*")).unwrap();
    lib.rebuild_projection().unwrap();
    assert_eq!(lib.stale_renders().unwrap(), 1);
    assert_eq!(lib.card(id).unwrap().unwrap().front_html, "<p><em>x</em></p>\n");
    assert_eq!(lib.rerender(64).unwrap(), 1);
    assert_eq!(lib.stale_renders().unwrap(), 0);
}

/// A slow import must not lock out another program writing the same file:
/// cards render outside the write lock.
#[test]
fn rendering_does_not_hold_the_write_lock() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let mut other = open(&path);
    let deck = other.create_deck("D", None).unwrap();
    // Each front highlights for about half a second, so the import renders
    // for longer than a write waits for the lock.
    let code = "export async function load<T extends Item>(id: string, opts?: Options): Promise<T | undefined> { const r = await fetch(`/api/${id}`); return r.ok ? (await r.json()) as T : undefined; }\n".repeat(200);
    let cards: Vec<_> =
        (0..14).map(|i| card(CardKind::Basic, &format!("{i}\n\n```typescript\n{code}```"))).collect();
    let import_path = path.clone();
    let import = std::thread::spawn(move || open(&import_path).add_cards(deck, cards).unwrap());
    std::thread::sleep(Duration::from_millis(500));
    let start = Instant::now();
    let written = other.create_deck("Other", None);
    let waited = start.elapsed();
    let ids = import.join().unwrap();
    assert!(written.is_ok(), "{written:?} after {waited:?}");
    assert!(waited < Duration::from_secs(2), "waited {waited:?} for the import's lock");
    assert_eq!(other.stale_renders().unwrap(), 0);
    assert!(other.card(ids[13]).unwrap().unwrap().front_html.contains("tok-keyword"));
}

/// One card highlights at most one allowance of code across all its fields.
#[test]
fn a_card_shares_one_highlighting_allowance() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("D", None).unwrap();
    let mut new = card(CardKind::Basic, &format!("```rust\n{}```", "let x = 1;\n".repeat(4_000)));
    new.back = "```rust\nlet y = 2;\n```".into();
    let id = lib.add_card(deck, new).unwrap();
    let detail = lib.card(id).unwrap().unwrap();
    assert!(detail.front_html.contains("tok-keyword"));
    assert!(!detail.back_html.contains("tok-"), "the front used the card's allowance: {}", detail.back_html);
}

/// An edit removes the card's stored render in its own transaction, so the
/// old HTML is never read as current, even if rendering after the commit
/// can't store anything.
#[test]
fn an_edit_never_leaves_the_old_render_current() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let mut lib = open(&path);
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic, "old")).unwrap();
    raw(
        &path,
        "CREATE TRIGGER no_insert BEFORE INSERT ON rendered BEGIN SELECT RAISE(ABORT, 'blocked'); END;
         CREATE TRIGGER no_update BEFORE UPDATE ON rendered BEGIN SELECT RAISE(ABORT, 'blocked'); END;",
    );
    lib.edit_card(id, vec![CardField::Front("new".into())]).unwrap();
    assert_eq!(lib.card(id).unwrap().unwrap().front_html, "<p>new</p>\n");
    assert_eq!(lib.stale_renders().unwrap(), 1);
}

/// Two programs opening the same old or new file at once both succeed: only
/// one of them upgrades it.
#[test]
fn two_programs_can_upgrade_a_file_at_once() {
    for round in 0..30 {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.kata");
        if round % 2 == 1 {
            drop(open(&path));
            raw(
                &path,
                &format!(
                    "{UNDO_V14} {UNDO_V13} {UNDO_V12} {UNDO_V11} {UNDO_V10} {UNDO_V9} {UNDO_V8} {UNDO_V7} {UNDO_V6} {UNDO_V5} {UNDO_V4} DROP TABLE rendered; DROP TABLE sync_counts; PRAGMA user_version = 1;"
                ),
            );
        }
        let gate = std::sync::Arc::new(std::sync::Barrier::new(2));
        let openers: Vec<_> = (0..2)
            .map(|_| {
                let (gate, path) = (gate.clone(), path.clone());
                std::thread::spawn(move || {
                    gate.wait();
                    Library::open(&path, Box::new(ManualClock::new(T0))).map(drop)
                })
            })
            .collect();
        for opener in openers {
            let opened = opener.join().unwrap();
            assert!(opened.is_ok(), "round {round}: {opened:?}");
        }
    }
}

/// The cache is derived data: a damaged row renders afresh instead of making
/// the card unreadable.
#[test]
fn a_damaged_render_falls_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let mut lib = open(&path);
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic, "*x*")).unwrap();
    raw(&path, "UPDATE rendered SET choices = 'not json', unhideable = '{';");
    assert_eq!(lib.card(id).unwrap().unwrap().front_html, "<p><em>x</em></p>\n");
    assert!(lib.next_prompt(Scope::All).unwrap().is_some());
}

/// A render from a newer renderer is left alone by an older build, also one
/// the newer build marked as timed out: it reads those cards on the fly
/// rather than storing older HTML over them (found by review: a marked one
/// was taken for stale and tried for ever).
#[test]
fn a_newer_render_is_not_overwritten() {
    let newer = i64::from(kata_render::RENDER_VERSION) + 1;
    for version in [newer, -newer] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.kata");
        let mut lib = open(&path);
        let deck = lib.create_deck("D", None).unwrap();
        lib.add_card(deck, card(CardKind::Basic, "x")).unwrap();
        raw(&path, &format!("UPDATE rendered SET version = {version}, front = 'newer';"));
        assert_eq!(lib.stale_renders().unwrap(), 0, "version {version}");
        assert_eq!(lib.rerender(10).unwrap(), 0, "version {version}");
        let front: String = Connection::open(&path)
            .unwrap()
            .query_row("SELECT front FROM rendered", [], |r| r.get(0))
            .unwrap();
        assert_eq!(front, "newer");
    }
}

/// A damaged version, the lowest number SQLite holds, never breaks the
/// count or the re-render (found by review: `abs` overflowed). It reads as
/// a newer Kata's timed-out render, so is left alone and read on the fly.
#[test]
fn a_damaged_version_breaks_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let mut lib = open(&path);
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic, "*x*")).unwrap();
    raw(&path, &format!("UPDATE rendered SET version = {};", i64::MIN));
    assert_eq!(lib.stale_renders().unwrap(), 0);
    assert_eq!(lib.rerender(10).unwrap(), 0);
    assert!(lib.card(id).unwrap().unwrap().front_html.contains("<em>x</em>"));
}

/// A big import saves and returns without rendering. Its cards read
/// correctly at once (rendered on the fly) and render in idle batches. A quit
/// part-way loses nothing: the rest are still waiting when the library opens
/// again.
#[test]
fn a_big_import_renders_later_and_survives_a_quit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let last = {
        let mut lib = open(&path);
        let deck = lib.create_deck("D", None).unwrap();
        let cards = (0..200).map(|i| card(CardKind::Basic, &format!("*card {i}*"))).collect();
        let ids = lib.add_cards(deck, cards).unwrap();
        assert_eq!(lib.stale_renders().unwrap(), 200, "nothing rendered during the import");
        assert_eq!(lib.card(ids[0]).unwrap().unwrap().front_html, "<p><em>card 0</em></p>\n");
        assert_eq!(lib.rerender(64).unwrap(), 64);
        ids[199]
        // The app quits here, part-way through.
    };
    let mut lib = open(&path);
    assert_eq!(lib.stale_renders().unwrap(), 136);
    while lib.rerender(64).unwrap() > 0 {}
    assert_eq!(lib.stale_renders().unwrap(), 0);
    assert_eq!(lib.card(last).unwrap().unwrap().front_html, "<p><em>card 199</em></p>\n");
}

/// A small change renders at once, so the cache stays warm while editing.
#[test]
fn a_small_change_renders_at_once() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("D", None).unwrap();
    let cards = (0..3).map(|i| card(CardKind::Basic, &format!("card {i}"))).collect();
    lib.add_cards(deck, cards).unwrap();
    assert_eq!(lib.stale_renders().unwrap(), 0);
}

/// Idle batches pick up where the last one stopped, and still catch a card
/// that went stale behind that point before reporting nothing left.
#[test]
fn a_card_gone_stale_mid_catch_up_still_renders() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let mut lib = open(&path);
    let deck = lib.create_deck("D", None).unwrap();
    let cards = (0..100).map(|i| card(CardKind::Basic, &format!("*card {i}*"))).collect();
    let mut ids = lib.add_cards(deck, cards).unwrap();
    ids.sort_by_key(kata_core::ids::CardId::as_uuid);
    assert_eq!(lib.rerender(64).unwrap(), 64);
    raw(&path, &format!("DELETE FROM rendered WHERE card = X'{}';", ids[0].as_uuid().simple()));
    assert_eq!(lib.stale_renders().unwrap(), 37);
    while lib.rerender(64).unwrap() > 0 {}
    assert_eq!(lib.stale_renders().unwrap(), 0);
}

/// A catch-up ends, leaving only cards that can't render, even when a whole
/// batch stores nothing.
#[test]
fn a_catch_up_ends_past_cards_that_wont_render() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let mut lib = open(&path);
    let deck = lib.create_deck("D", None).unwrap();
    let cards = (0..100).map(|i| card(CardKind::Basic, &format!("card {i}"))).collect();
    let mut ids = lib.add_cards(deck, cards).unwrap();
    ids.sort_by_key(kata_core::ids::CardId::as_uuid);
    // The first whole batch, by id, can't be decoded.
    let bad: Vec<String> = ids[..64].iter().map(|id| format!("X'{}'", id.as_uuid().simple())).collect();
    raw(&path, &format!("UPDATE cards SET choices = 'not json' WHERE id IN ({});", bad.join(",")));
    let mut calls = 0;
    while lib.rerender(64).unwrap() > 0 {
        calls += 1;
        assert!(calls < 20, "the catch-up never ends");
    }
    assert_eq!(lib.stale_renders().unwrap(), 64);
}

/// Cards that go stale behind the bookmark still render, even when the
/// batch before stored nothing (found by review: the pass ended there).
#[test]
fn a_rebuild_after_a_fruitless_batch_still_renders_everything() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let mut lib = open(&path);
    let deck = lib.create_deck("D", None).unwrap();
    let cards = (0..200).map(|i| card(CardKind::Basic, &format!("card {i}"))).collect();
    let mut ids = lib.add_cards(deck, cards).unwrap();
    while lib.rerender(64).unwrap() > 0 {}
    ids.sort_by_key(kata_core::ids::CardId::as_uuid);
    let last = format!("X'{}'", ids[199].as_uuid().simple());
    raw(
        &path,
        &format!(
            "UPDATE cards SET kind = 'future' WHERE id = {last}; DELETE FROM rendered WHERE card = {last};"
        ),
    );
    assert_eq!(lib.rerender(64).unwrap(), 1, "looks at the card it can't render");
    // The rebuild replays the events, so every card is renderable again.
    lib.rebuild_projection().unwrap();
    let mut calls = 0;
    while lib.rerender(64).unwrap() > 0 {
        calls += 1;
        assert!(calls < 20, "the catch-up never ends");
    }
    assert_eq!(lib.stale_renders().unwrap(), 0);
}

/// A skipped card that stops being stale (deleted, or rendered by another
/// copy of Kata) never hides a card that went stale behind the bookmark
/// (found by review: the pass compared counts, not cards).
#[test]
fn a_skipped_card_gone_never_hides_a_stale_one() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let mut lib = open(&path);
    let deck = lib.create_deck("D", None).unwrap();
    let cards = (0..200).map(|i| card(CardKind::Basic, &format!("card {i}"))).collect();
    let mut ids = lib.add_cards(deck, cards).unwrap();
    while lib.rerender(64).unwrap() > 0 {}
    ids.sort_by_key(kata_core::ids::CardId::as_uuid);
    let hex = |i: usize| format!("X'{}'", ids[i].as_uuid().simple());
    let bad = hex(150);
    raw(
        &path,
        &format!(
            "UPDATE cards SET kind = 'future' WHERE id = {bad}; DELETE FROM rendered WHERE card = {bad};"
        ),
    );
    assert_eq!(lib.rerender(64).unwrap(), 1, "looks at the card it can't render");
    // Elsewhere, the skipped card is deleted and an earlier card goes stale.
    let early = hex(10);
    raw(
        &path,
        &format!("UPDATE cards SET live = 0 WHERE id = {bad}; DELETE FROM rendered WHERE card = {early};"),
    );
    while lib.rerender(64).unwrap() > 0 {}
    assert_eq!(lib.stale_renders().unwrap(), 0);
}

/// A card the pass skipped as undecodable is looked at again once an edit
/// reaches it, even in a sync too big to render at once (found by review:
/// the skipped card waited for the next session).
#[test]
fn a_skipped_card_edited_since_is_rendered_in_the_same_pass() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let mut lib = open(&path);
    let deck = lib.create_deck("D", None).unwrap();
    let cards = (0..200).map(|i| card(CardKind::Basic, &format!("card {i}"))).collect();
    let mut ids = lib.add_cards(deck, cards).unwrap();
    while lib.rerender(64).unwrap() > 0 {}
    let mut other = Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap();
    send(&lib, &mut other);
    ids.sort_by_key(kata_core::ids::CardId::as_uuid);
    let bad = format!("X'{}'", ids[150].as_uuid().simple());
    raw(
        &path,
        &format!(
            "UPDATE cards SET kind = 'future' WHERE id = {bad}; DELETE FROM rendered WHERE card = {bad};"
        ),
    );
    assert_eq!(lib.rerender(64).unwrap(), 1, "looks at the card it can't render");
    // The card is mended, then edited on another device with 49 others.
    raw(&path, &format!("UPDATE cards SET kind = 'basic' WHERE id = {bad};"));
    for &id in &ids[150..] {
        other.edit_card(id, vec![CardField::Front("edited".into())]).unwrap();
    }
    send(&other, &mut lib);
    let mut calls = 0;
    while lib.rerender(64).unwrap() > 0 {
        calls += 1;
        assert!(calls < 20, "the catch-up never ends");
    }
    assert_eq!(lib.stale_renders().unwrap(), 0);
}

/// A small edit to a card that still won't decode keeps it skipped, so the
/// pass doesn't start again just to look at it (found by review).
#[test]
fn a_skipped_card_edited_but_still_undecodable_stays_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let mut lib = open(&path);
    let deck = lib.create_deck("D", None).unwrap();
    let cards = (0..200).map(|i| card(CardKind::Basic, &format!("card {i}"))).collect();
    let mut ids = lib.add_cards(deck, cards).unwrap();
    while lib.rerender(64).unwrap() > 0 {}
    let mut other = Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap();
    send(&lib, &mut other);
    ids.sort_by_key(kata_core::ids::CardId::as_uuid);
    let bad = format!("X'{}'", ids[10].as_uuid().simple());
    raw(&path, &format!("UPDATE cards SET choices = 'not a list' WHERE id = {bad}; DELETE FROM rendered;"));
    // The pass's first batch skips the card; then a small edit reaches it.
    assert_eq!(lib.rerender(64).unwrap(), 64);
    other.edit_card(ids[10], vec![CardField::Front("edited".into())]).unwrap();
    send(&other, &mut lib);
    let mut looked = 0;
    loop {
        let n = lib.rerender(64).unwrap();
        if n == 0 {
            break;
        }
        looked += n;
    }
    assert_eq!(looked, 136, "the pass looked at the card again");
}

/// A clock that stalls past the probe's share of the time limit over its
/// first three reads (a field's start, its probe's start, its first look),
/// then runs normally.
struct StallsOnce(std::sync::Mutex<(u32, Duration)>);

impl kata_render::RenderClock for StallsOnce {
    fn now(&self) -> Duration {
        let mut state = self.0.lock().unwrap();
        state.0 += 1;
        let step = if state.0 <= 3 { Duration::from_millis(1_500) } else { Duration::from_micros(1) };
        state.1 += step;
        state.1
    }
}

/// A clock that moves on by its step each time it is read.
struct Ticking(Duration, std::sync::Mutex<Duration>);

impl kata_render::RenderClock for Ticking {
    fn now(&self) -> Duration {
        let mut now = self.1.lock().unwrap();
        *now += self.0;
        *now
    }
}

/// The reports logged.
type Logged = std::sync::Arc<std::sync::Mutex<Vec<FieldReport>>>;

struct Log(Logged);

impl RenderLog for Log {
    fn field(&self, report: &FieldReport) {
        self.0.lock().unwrap().push(*report);
    }
}

/// Every field shown as text is logged by card and field, however quick,
/// so its cause can be found; no card text is passed on.
#[test]
fn fallbacks_are_logged_by_card_and_field() {
    let (mut lib, _) = device_at(T0);
    let logged = Logged::default();
    lib.log_renders(Box::new(Log(std::sync::Arc::clone(&logged))));
    let deck = lib.create_deck("D", None).unwrap();
    let mut new = card(CardKind::Basic, "fine");
    // Slow for the sanitiser's writer: shown as plain text.
    new.back = "\u{b0}".repeat(100_000);
    let id = lib.add_card(deck, new).unwrap();
    let report = FieldReport {
        card: id,
        field: RenderedField::Back,
        took: None,
        fallback: Fallback::PlainText,
        timed_out: false,
    };
    assert_eq!(*logged.lock().unwrap(), [report]);
}

/// A field over half a second is logged though nothing fell back, once, as
/// its card is stored; reading a card never logs, even one rendered as it is
/// read (found by review: untested).
#[test]
fn slow_fields_are_logged_when_stored_never_on_reads() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let slow = Duration::from_millis(600);
    let logged = Logged::default();
    let id = {
        let mut lib = open(&path);
        lib.time_renders(Box::new(Ticking(slow, std::sync::Mutex::default())));
        lib.log_renders(Box::new(Log(std::sync::Arc::clone(&logged))));
        let deck = lib.create_deck("D", None).unwrap();
        lib.add_card(deck, card(CardKind::Basic, "fine")).unwrap()
    };
    let fields: Vec<_> =
        logged.lock().unwrap().iter().map(|r| (r.card, r.field, r.took, r.fallback)).collect();
    let slow_field = |field| (id, field, Some(slow), Fallback::None);
    assert_eq!(fields, [RenderedField::Front, RenderedField::Back, RenderedField::Extra].map(slow_field));
    raw(&path, "DELETE FROM rendered;");
    let mut lib = open(&path);
    lib.time_renders(Box::new(Ticking(slow, std::sync::Mutex::default())));
    let read = Logged::default();
    lib.log_renders(Box::new(Log(std::sync::Arc::clone(&read))));
    assert!(lib.card(id).unwrap().unwrap().front_html.contains("fine"));
    assert_eq!(read.lock().unwrap().len(), 0, "a read was logged");
}

/// A rebuild renders again a card held back for the session as timed out,
/// rather than leaving it to render on every read (found by review).
#[test]
fn a_rebuild_renders_a_timed_out_card_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let mut lib = open(&path);
    lib.time_renders(Box::new(StallsOnce(std::sync::Mutex::default())));
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic, &"<span>word</span> ".repeat(3_000))).unwrap();
    lib.rebuild_projection().unwrap();
    while lib.rerender(100).unwrap() > 0 {}
    assert_eq!(lib.stale_renders().unwrap(), 0);
    assert!(lib.card(id).unwrap().unwrap().front_html.contains("<span>word</span>"));
}

/// A field that ran out of time (a stall, a busy device) shows as text at
/// once but is tried again at the next launch, not kept as text for good
/// (found by review).
#[test]
fn a_timed_out_render_is_tried_again_at_the_next_launch() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let id = {
        let mut lib = open(&path);
        lib.time_renders(Box::new(StallsOnce(std::sync::Mutex::default())));
        let deck = lib.create_deck("D", None).unwrap();
        let id = lib.add_card(deck, card(CardKind::Basic, &"<span>word</span> ".repeat(3_000))).unwrap();
        assert!(lib.card(id).unwrap().unwrap().front_html.contains("&lt;span&gt;"));
        while lib.rerender(100).unwrap() > 0 {}
        assert!(
            lib.card(id).unwrap().unwrap().front_html.contains("&lt;span&gt;"),
            "tried again this session"
        );
        id
    };
    let mut lib = open(&path);
    assert_eq!(lib.stale_renders().unwrap(), 1);
    assert!(lib.card(id).unwrap().unwrap().front_html.contains("&lt;span&gt;"), "not shown at once");
    lib.rerender(100).unwrap();
    assert_eq!(lib.stale_renders().unwrap(), 0);
    assert!(lib.card(id).unwrap().unwrap().front_html.contains("<span>word</span>"));
}

/// A Phase 1 file asked a cloze for `{{c1::` text the current rules don't
/// count as a cloze (an unclosed or outer nested one). Its upgrade drops
/// those prompts, so review never asks a cloze the card doesn't hide (found
/// by review).
#[test]
fn an_upgrade_drops_prompts_from_the_old_cloze_rules() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let id = {
        let mut lib = open(&path);
        let deck = lib.create_deck("D", None).unwrap();
        lib.add_card(deck, card(CardKind::Cloze, "{{c1::a {{c2::b}} c}}")).unwrap()
    };
    let card_hex = format!("X'{}'", id.as_uuid().simple());
    // What a Phase 1 build left: the outer cloze asked too.
    raw(
        &path,
        &format!(
            "{UNDO_V14} {UNDO_V13} {UNDO_V12} {UNDO_V11} {UNDO_V10} {UNDO_V9} {UNDO_V8} {UNDO_V7} {UNDO_V6} {UNDO_V5} {UNDO_V4}
             INSERT INTO prompts (card, key, ord, active, deck, studyable)
             SELECT card, 'c1', 2, 1, deck, studyable FROM prompts WHERE card = {card_hex};
             DROP TABLE rendered; DROP TABLE sync_counts; PRAGMA user_version = 1;"
        ),
    );
    let lib = open(&path);
    let asked: Vec<String> = Connection::open(&path)
        .unwrap()
        .prepare(&format!("SELECT key FROM prompts WHERE card = {card_hex} AND active = 1 ORDER BY key"))
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(asked, ["c2"]);
    let next = lib.next_prompt(Scope::All).unwrap().unwrap();
    assert_eq!(next.prompt.key.to_string(), "c2");
}

/// A card the pass skipped as undecodable, repaired by a rebuild, renders
/// in the next batch, even as the only stale card (found by review: the old
/// skip hid it).
#[test]
fn a_rebuild_forgets_the_cards_a_pass_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let mut lib = open(&path);
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic, "only")).unwrap();
    let hex = format!("X'{}'", id.as_uuid().simple());
    raw(
        &path,
        &format!(
            "UPDATE cards SET kind = 'future' WHERE id = {hex}; DELETE FROM rendered WHERE card = {hex};"
        ),
    );
    assert_eq!(lib.rerender(64).unwrap(), 1, "looks at the card it can't render");
    lib.rebuild_projection().unwrap();
    while lib.rerender(64).unwrap() > 0 {}
    assert_eq!(lib.stale_renders().unwrap(), 0);
}

/// A card held back as timed out is held back only while its timed-out
/// render stands: once another program changes the card and removes that
/// render, leaving it to render later, this copy renders it (found by
/// review: it was read on the fly all session).
#[test]
fn a_timed_out_card_changed_elsewhere_renders_this_session() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let mut lib = open(&path);
    lib.time_renders(Box::new(StallsOnce(std::sync::Mutex::default())));
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic, &"<span>word</span> ".repeat(3_000))).unwrap();
    while lib.rerender(100).unwrap() > 0 {}
    assert_eq!(lib.stale_renders().unwrap(), 1, "held back as timed out");
    // Another program edits it in a big change: its render goes, for later.
    let hex = format!("X'{}'", id.as_uuid().simple());
    raw(
        &path,
        &format!(
            "UPDATE cards SET front = 'changed' WHERE id = {hex}; DELETE FROM rendered WHERE card = {hex};"
        ),
    );
    while lib.rerender(100).unwrap() > 0 {}
    assert_eq!(lib.stale_renders().unwrap(), 0);
}
