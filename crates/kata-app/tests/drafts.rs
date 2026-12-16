// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Drafts list's calls: every draft and suggested change, each shown
//! with what it changes, kept or discarded by id; and installing the `kata`
//! command the app carries.

use std::fs;

use kata_app::connections::{install_cli_at, installed_at};
use kata_app::drafts::{discard_cards, draft_cards, draft_counts, draft_ids, keep_cards};
use kata_core::clock::SystemClock;
use kata_core::event::{DraftNote, Suggestion};
use kata_core::model::{CardKind, NewCard};
use kata_core::store::Library;

fn card(front: &str) -> NewCard {
    NewCard {
        kind: CardKind::Basic,
        front: front.into(),
        back: "Back".into(),
        extra: String::new(),
        tags: vec![],
    }
}

fn note(by: &str) -> DraftNote {
    DraftNote { by: by.into(), source: Some("Cell notes".into()), passage: None }
}

#[test]
fn drafts_and_suggestions_list_keep_and_discard() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::open(&dir.path().join("library.kata"), Box::new(SystemClock)).unwrap();
    let deck = lib.create_deck("Biology", None).unwrap();
    let own = lib.add_cards(deck, vec![card("Own card")]).unwrap()[0];
    let drafts = lib
        .add_cards_as(
            deck,
            vec![(card("Draft one"), vec![]), (card("Draft two"), vec![])],
            Some(&note("Claude Desktop")),
        )
        .unwrap();
    lib.suggest(
        own,
        Suggestion {
            front: None,
            back: Some("**Better** back".into()),
            extra: None,
            tags: None,
            note: note("Claude Code"),
        },
    )
    .unwrap();

    let counts = draft_counts(&lib).unwrap();
    assert_eq!((counts.drafts, counts.suggestions), (2, 1));
    let ids = draft_ids(&lib).unwrap();
    assert_eq!(ids.len(), 3);
    let shown = draft_cards(&lib, &ids).unwrap();
    let suggested = shown.iter().find(|c| c.id == own).unwrap();
    let change = suggested.suggestion.as_ref().unwrap();
    assert!(change.back_html.as_deref().unwrap().contains("<strong>Better</strong>"), "rendered");
    assert_eq!(change.front_html, None, "only the fields it changes");
    assert_eq!(change.note.by, "Claude Code");
    let draft = shown.iter().find(|c| c.id == drafts[0]).unwrap();
    assert_eq!(draft.draft.as_ref().unwrap().by, "Claude Desktop");
    assert!(draft.front_html.contains("Draft one"));

    let kept =
        keep_cards(&mut lib, &[drafts[0].to_string(), own.to_string()], &std::collections::HashMap::new())
            .unwrap();
    assert_eq!((kept.drafts, kept.suggestions), (1, 1));
    assert!(lib.card(drafts[0]).unwrap().unwrap().draft.is_none());
    assert_eq!(lib.card(own).unwrap().unwrap().back, "**Better** back");
    let discarded =
        discard_cards(&mut lib, &[drafts[1].to_string()], &std::collections::HashMap::new()).unwrap();
    assert_eq!(discarded.drafts, 1);
    assert_eq!(draft_ids(&lib).unwrap(), Vec::<String>::new());
    assert!(draft_cards(&lib, &["not an id".into()]).is_err());
}

#[test]
fn the_kata_command_installs_as_a_link_and_leaves_others_alone() {
    let dir = tempfile::tempdir().unwrap();
    let bundled = dir.path().join("Kata.app/Contents/MacOS/kata");
    fs::create_dir_all(bundled.parent().unwrap()).unwrap();
    fs::write(&bundled, "binary").unwrap();
    let home = dir.path().join("home");
    let link = install_cli_at(&home, &bundled).unwrap();
    assert_eq!(link, home.join(".local/bin/kata"));
    assert_eq!(fs::read_link(&link).unwrap(), bundled);
    // Again: the link is replaced, as after the app moves.
    let moved = dir.path().join("Moved/Kata.app/Contents/MacOS/kata");
    fs::create_dir_all(moved.parent().unwrap()).unwrap();
    fs::write(&moved, "binary").unwrap();
    install_cli_at(&home, &moved).unwrap();
    assert_eq!(fs::read_link(&link).unwrap(), moved);
    // Someone else's file there is left alone.
    fs::remove_file(&link).unwrap();
    fs::write(&link, "another kata").unwrap();
    let refused = install_cli_at(&home, &bundled).unwrap_err();
    assert!(refused.contains("already"), "{refused}");
    assert_eq!(fs::read_to_string(&link).unwrap(), "another kata");
    // Something else at the staging name beside it is left alone too.
    fs::remove_file(&link).unwrap();
    fs::write(link.with_file_name("kata.next"), "someone's").unwrap();
    install_cli_at(&home, &bundled).unwrap();
    assert_eq!(fs::read_to_string(link.with_file_name("kata.next")).unwrap(), "someone's");
    assert!(installed_at(&home));
    // A link to an app since moved or deleted isn't a command.
    fs::remove_file(&bundled).unwrap();
    assert!(!installed_at(&home), "a dangling link isn't installed");
    fs::write(&bundled, "binary").unwrap();
    // Another tool's `kata` (pipx and uv link theirs here too) is left
    // alone, and isn't Kata's command installed.
    fs::remove_file(&link).unwrap();
    let theirs = dir.path().join("venv/bin/kata");
    fs::create_dir_all(theirs.parent().unwrap()).unwrap();
    fs::write(&theirs, "another tool").unwrap();
    std::os::unix::fs::symlink(&theirs, &link).unwrap();
    assert!(!installed_at(&home), "another tool's kata isn't Kata's");
    let refused = install_cli_at(&home, &bundled).unwrap_err();
    assert!(refused.contains("already"), "{refused}");
    assert_eq!(fs::read_link(&link).unwrap(), theirs);
    // Another tool's link into a folder this account can't look in exists
    // all the same: left alone, not taken for one that leads nowhere.
    fs::remove_file(&link).unwrap();
    let locked = dir.path().join("locked");
    fs::create_dir_all(&locked).unwrap();
    // There, so the link is refused even where the folder can be looked in.
    fs::write(locked.join("kata"), "another tool").unwrap();
    std::os::unix::fs::symlink(locked.join("kata"), &link).unwrap();
    fs::set_permissions(&locked, std::os::unix::fs::PermissionsExt::from_mode(0o000)).unwrap();
    let refused = install_cli_at(&home, &bundled);
    fs::set_permissions(&locked, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    assert!(refused.unwrap_err().contains("already"));
    assert_eq!(fs::read_link(&link).unwrap(), locked.join("kata"));
    // Another tool's link to a command since deleted is replaced.
    fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(dir.path().join("venv-gone/bin/kata"), &link).unwrap();
    install_cli_at(&home, &bundled).unwrap();
    assert_eq!(fs::read_link(&link).unwrap(), bundled);
    // A link left by a Kata since deleted is replaced.
    fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(dir.path().join("Gone/Kata.app/Contents/MacOS/kata"), &link).unwrap();
    install_cli_at(&home, &bundled).unwrap();
    assert_eq!(fs::read_link(&link).unwrap(), bundled);
    // A build without the command says so.
    let missing = install_cli_at(&dir.path().join("other"), &dir.path().join("nothing/kata")).unwrap_err();
    assert!(missing.contains("doesn't carry"), "{missing}");
}

/// What Drafts shows carries the card's version, and Keep or Discard given
/// it leave a card that changed meanwhile waiting; a multiple-choice
/// draft shows the choices Keep keeps.
#[test]
fn a_draft_changed_since_it_showed_waits_and_shows_its_choices() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::open(&dir.path().join("library.kata"), Box::new(SystemClock)).unwrap();
    let deck = lib.create_deck("Biology", None).unwrap();
    let mc = NewCard { kind: CardKind::MultipleChoice, ..card("Which organelle?") };
    let drafts = lib
        .add_cards_as(
            deck,
            vec![(mc, vec!["*Ribosome*".into()]), (card("Draft two"), vec![])],
            Some(&note("Claude Desktop")),
        )
        .unwrap();
    let ids: Vec<String> = drafts.iter().map(ToString::to_string).collect();
    let shown = draft_cards(&lib, &ids).unwrap();
    assert_eq!(shown[0].choices_html.len(), 1);
    assert!(shown[0].choices_html[0].contains("<em>Ribosome</em>"));

    let versions: std::collections::HashMap<String, String> =
        shown.iter().map(|c| (c.id.to_string(), c.version.clone())).collect();
    lib.suggest(
        drafts[0],
        Suggestion {
            front: Some("Which organelle, again?".into()),
            back: None,
            extra: None,
            tags: None,
            note: note("Claude Code"),
        },
    )
    .unwrap();
    let kept = keep_cards(&mut lib, &ids, &versions).unwrap();
    assert_eq!((kept.drafts, kept.changed), (1, 1));
    assert!(lib.card(drafts[0]).unwrap().unwrap().draft.is_some(), "left waiting");
    let discarded = discard_cards(&mut lib, &ids[..1], &versions).unwrap();
    assert_eq!((discarded.drafts, discarded.changed), (0, 1));
}
