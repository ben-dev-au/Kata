// SPDX-License-Identifier: AGPL-3.0-or-later
//! Debug builds only, for `scripts/quit-test.sh`: `--queue-test <folder>`
//! opens a library in `folder` instead of the app's own, adds a made-up
//! card, holds the writer so only the drain on quitting writes, queues
//! three answers to it and an edit of it, and prints `queued`, then goes on
//! changing the edit (`After 1`, `After 2`...), as typing would, printing
//! each. The script quits the app and checks the answers and the last
//! change were written.

use std::path::PathBuf;
use std::sync::Arc;

use kata_core::model::{CardKind, Grade, StudyMode};

use crate::commands::{self, CardEdit, CardInput, CommandError, PromptInput};
use crate::state::Shared;

const FLAG: &str = "--queue-test";

/// The folder after the flag, if the app was started with it.
pub fn folder() -> Option<PathBuf> {
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        if arg == FLAG {
            return args.next().map(PathBuf::from);
        }
    }
    None
}

/// Once the library is open: add the card, queue the writes, say so.
pub fn start(shared: &Arc<Shared>) {
    let shared = Arc::clone(shared);
    std::thread::spawn(move || {
        let made = shared.with(|lib| {
            let deck = commands::create_deck(lib, "Quit test", None)?;
            let card = CardInput {
                kind: CardKind::Basic,
                front: "Before".into(),
                back: "Answer".into(),
                extra: String::new(),
                choices: vec![],
                tags: vec![],
            };
            let id = commands::add_cards(lib, &deck, vec![card])?.pop().ok_or(CommandError::Gone)?;
            let seen = commands::card_for_edit(lib, &id)?.ok_or(CommandError::Gone)?.seen;
            Ok((id, seen))
        });
        let Ok((card, seen)) = made else {
            eprintln!("kata: the queue test couldn't add its card: {made:?}");
            return;
        };
        // Otherwise the writer saves the answers at once, and a drain that
        // lost them would still pass.
        shared.hold_writer();
        let prompt = PromptInput { card: card.clone(), key: "front".into() };
        for grade in [Grade::Again, Grade::Good, Grade::Easy] {
            if let Err(e) = shared.review_later(&prompt, grade, StudyMode::Flip, 1_000) {
                eprintln!("kata: the queue test couldn't queue an answer: {e:?}");
                return;
            }
        }
        let typed = |n: u32| CardEdit {
            deck: None,
            kind: None,
            front: Some(format!("After {n}")),
            back: None,
            extra: None,
            choices: None,
            nice: None,
            tags: None,
        };
        if let Err(e) = shared.edit_card_later(&card, "quit-test", &seen, typed(0)) {
            eprintln!("kata: the queue test couldn't queue its edit: {e:?}");
            return;
        }
        println!("queued");
        println!("typed After 0");
        // Still typing when the app quits: each change restarts the edit's
        // half second, so the last is written only by the drain on quitting.
        for n in 1.. {
            std::thread::sleep(std::time::Duration::from_millis(100));
            if shared.edit_card_later(&card, "quit-test", &seen, typed(n)).is_err() {
                return;
            }
            println!("typed After {n}");
        }
    });
}
