// SPDX-License-Identifier: AGPL-3.0-or-later
//! Helpers shared by the integration tests.
#![allow(dead_code, reason = "each test file uses a different subset")]

use kata_core::clock::ManualClock;
use kata_core::model::{CardKind, NewCard};
use kata_core::store::{ApplyReport, Library};

pub const T0: i64 = 1_764_800_000_000;
pub const HOUR_MS: i64 = 3_600_000;

/// SQL that takes away what schema version 14 added, so a test can make the
/// file an older build left. Run it before `UNDO_V13`.
pub const UNDO_V14: &str = "DROP TABLE strong_spans;";

/// SQL that takes away what schema version 13 added, so a test can make the
/// file an older build left. Run it before `UNDO_V12`.
pub const UNDO_V13: &str = "DROP TABLE media_unused_since;";

/// SQL that takes away what schema version 12 added, so a test can make the
/// file an older build left. Run it before `UNDO_V11`.
pub const UNDO_V12: &str = "DROP INDEX events_by_clock; DROP INDEX events_by_target;";

/// SQL that takes away what schema version 11 added, so a test can make the
/// file an older build left. Run it before `UNDO_V10`.
pub const UNDO_V11: &str = "DROP INDEX cards_waiting;
    DROP INDEX cards_by_api_id;
    DROP INDEX decks_by_api_id;
    DROP INDEX collections_by_api_id;
    DROP INDEX cards_by_progress;
    CREATE INDEX cards_by_progress ON cards (deck, suspended, progress) WHERE live = 1;
    ALTER TABLE cards DROP COLUMN draft;
    ALTER TABLE cards DROP COLUMN suggestion;
    ALTER TABLE cards DROP COLUMN api_id;
    ALTER TABLE decks DROP COLUMN api_id;
    ALTER TABLE collections DROP COLUMN api_id;";

/// SQL that takes away what schema version 10 added, so a test can make the
/// file an older build left. Run it before `UNDO_V9`.
pub const UNDO_V10: &str = "DROP INDEX cards_by_source;
    ALTER TABLE cards DROP COLUMN source;
    ALTER TABLE cards DROP COLUMN source_version;
    ALTER TABLE cards DROP COLUMN source_answers;";

/// SQL that takes away what schema version 9 added. Run it before `UNDO_V8`.
pub const UNDO_V9: &str = "ALTER TABLE collections DROP COLUMN delete_batch;
    ALTER TABLE decks DROP COLUMN delete_batch;
    ALTER TABLE cards DROP COLUMN delete_batch;";

/// SQL that takes away what schema version 8 added, so a test can make the
/// file an older build left. Run it before setting the older version.
pub const UNDO_V8: &str = "DROP INDEX decks_by_parent;
    DROP INDEX decks_by_tree_parent;
    DROP INDEX cards_by_deck_edited;
    DROP INDEX cards_by_deck_studied;
    ALTER TABLE decks DROP COLUMN edited;
    ALTER TABLE cards DROP COLUMN edited;
    ALTER TABLE cards DROP COLUMN studied;
    ALTER TABLE decks DROP COLUMN parent;
    ALTER TABLE decks DROP COLUMN archived;
    ALTER TABLE decks DROP COLUMN tree_parent;
    ALTER TABLE decks DROP COLUMN tree_collection;
    ALTER TABLE decks DROP COLUMN path_key;
    ALTER TABLE decks DROP COLUMN hidden;
    ALTER TABLE collections DROP COLUMN archived;";

/// SQL that takes away what schema version 5 added, so a test can make the
/// file an older build left. Run it before `UNDO_V4` and setting the version.
pub const UNDO_V5: &str = "DROP TABLE retracted;";
/// Turns a version 6 file back into version 5. Run it before `UNDO_V5`.
pub const UNDO_V6: &str = "ALTER TABLE decks DROP COLUMN code_language;";
/// Turns a version 7 file back into version 6. Run it before `UNDO_V6`.
pub const UNDO_V7: &str = "DROP INDEX first_answers;
    ALTER TABLE reviews DROP COLUMN first;
    DROP TABLE settings;
    DROP INDEX prompts_for_today;
    ALTER TABLE prompts DROP COLUMN nice;
    ALTER TABLE prompts DROP COLUMN added;
    ALTER TABLE cards DROP COLUMN nice;
    ALTER TABLE cards DROP COLUMN added;
    ALTER TABLE decks DROP COLUMN assessments;
    ALTER TABLE decks DROP COLUMN nice;";

/// SQL that takes away what schema version 4 added, so a test can make the
/// file an older build left. Run it before setting the older version.
pub const UNDO_V4: &str = "DROP TRIGGER card_text_on_insert;
    DROP TRIGGER card_text_on_update;
    DROP TRIGGER card_text_on_delete;
    DROP TABLE card_text;
    DROP TRIGGER progress_on_prompt_insert;
    DROP TRIGGER progress_on_prompt_update;
    DROP TRIGGER progress_on_prompt_delete;
    DROP INDEX cards_by_progress;
    DROP INDEX cards_by_state;
    DROP INDEX reviews_by_time;
    ALTER TABLE cards DROP COLUMN progress;
    ALTER TABLE cards DROP COLUMN asked;
    ALTER TABLE cards DROP COLUMN reviewed;
    ALTER TABLE cards DROP COLUMN strong;";

/// Turns a library file into what an early build of schema version 4 left,
/// at any later version: a card's progress worked out from its prompts each
/// time, with no counts on the card.
pub const AS_EARLY_V4: &str = "DROP TRIGGER card_text_on_update;
    DROP TRIGGER progress_on_prompt_insert;
    DROP TRIGGER progress_on_prompt_update;
    DROP TRIGGER progress_on_prompt_delete;
    ALTER TABLE cards DROP COLUMN asked;
    ALTER TABLE cards DROP COLUMN reviewed;
    ALTER TABLE cards DROP COLUMN strong;
    CREATE TRIGGER progress_on_prompt_insert AFTER INSERT ON prompts BEGIN
      UPDATE cards SET progress = 'learning' WHERE id = NEW.card AND NEW.last_review IS NOT NULL;
    END;
    CREATE TRIGGER progress_on_prompt_update AFTER UPDATE OF card, active, last_review, stability ON prompts BEGIN
      UPDATE cards SET progress = 'learning' WHERE id = NEW.card AND NEW.last_review IS NOT NULL;
    END;
    CREATE TRIGGER progress_on_prompt_delete AFTER DELETE ON prompts BEGIN
      UPDATE cards SET progress = 'new' WHERE id = OLD.card;
    END;
    CREATE TRIGGER card_text_on_update AFTER UPDATE OF front, back, extra, live ON cards BEGIN
      INSERT INTO card_text (card_text, rowid, front, back, extra)
        SELECT 'delete', OLD.rowid, OLD.front, OLD.back, OLD.extra WHERE OLD.live = 1;
      INSERT INTO card_text (rowid, front, back, extra)
        SELECT NEW.rowid, NEW.front, NEW.back, NEW.extra WHERE NEW.live = 1;
    END;";

/// A library on a clock the test controls.
pub fn device_at(ms: i64) -> (Library, ManualClock) {
    let clock = ManualClock::new(ms);
    (Library::open_in_memory(Box::new(clock.clone())).unwrap(), clock)
}

pub fn card(kind: CardKind, front: &str) -> NewCard {
    NewCard { kind, front: front.into(), back: "A".into(), extra: String::new(), tags: vec![] }
}

/// Sends `from` everything `to` hasn't seen.
pub fn send(from: &Library, to: &mut Library) -> ApplyReport {
    to.apply_remote(&from.events_since(&to.version_vector().unwrap()).unwrap()).unwrap()
}

/// Both devices send each other what the other hasn't seen.
pub fn exchange(a: &mut Library, b: &mut Library) {
    let to_b = a.events_since(&b.version_vector().unwrap()).unwrap();
    let to_a = b.events_since(&a.version_vector().unwrap()).unwrap();
    a.apply_remote(&to_a).unwrap();
    b.apply_remote(&to_b).unwrap();
}
