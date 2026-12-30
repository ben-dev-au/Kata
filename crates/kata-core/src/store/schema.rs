// SPDX-License-Identifier: AGPL-3.0-or-later
//! The database schema and its version.

use std::time::Duration;

use rusqlite::{Connection, ErrorCode, TransactionBehavior};

use super::BUSY_TIMEOUT;

use crate::error::{CoreError, Result};

/// The schema this build reads and writes.
pub const SCHEMA_VERSION: u32 = 14;

const V1: &str = "
CREATE TABLE meta (
    key TEXT PRIMARY KEY,
    value ANY NOT NULL
) STRICT;

CREATE TABLE events (
    device BLOB NOT NULL,
    seq INTEGER NOT NULL,
    hlc BLOB NOT NULL,
    body TEXT NOT NULL,
    PRIMARY KEY (device, seq)
) STRICT;

CREATE TABLE field_clocks (
    entity BLOB NOT NULL,
    field TEXT NOT NULL,
    hlc BLOB NOT NULL,
    PRIMARY KEY (entity, field)
) STRICT, WITHOUT ROWID;

CREATE TABLE collections (
    id BLOB PRIMARY KEY,
    name TEXT NOT NULL DEFAULT '',
    touch BLOB,
    deleted BLOB,
    live INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE TABLE decks (
    id BLOB PRIMARY KEY,
    name TEXT NOT NULL DEFAULT '',
    collection BLOB,
    touch BLOB,
    deleted BLOB,
    live INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE TABLE cards (
    id BLOB PRIMARY KEY,
    deck BLOB,
    kind TEXT,
    front TEXT NOT NULL DEFAULT '',
    back TEXT NOT NULL DEFAULT '',
    extra TEXT NOT NULL DEFAULT '',
    tags TEXT NOT NULL DEFAULT '[]',
    suspended INTEGER NOT NULL DEFAULT 0,
    choices TEXT NOT NULL DEFAULT '[]',
    touch BLOB,
    deleted BLOB,
    live INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE INDEX cards_by_deck ON cards (deck, id) WHERE live = 1;

CREATE TABLE reviews (
    device BLOB NOT NULL,
    seq INTEGER NOT NULL,
    card BLOB NOT NULL,
    key TEXT NOT NULL,
    grade INTEGER NOT NULL,
    mode TEXT NOT NULL,
    at INTEGER NOT NULL,
    duration INTEGER NOT NULL,
    PRIMARY KEY (device, seq)
) STRICT;

CREATE INDEX reviews_by_prompt ON reviews (card, key);

CREATE TABLE prompts (
    card BLOB NOT NULL,
    key TEXT NOT NULL,
    ord INTEGER NOT NULL,
    active INTEGER NOT NULL DEFAULT 0,
    -- Copies of the card's deck and of whether it can be studied (live and
    -- not suspended), kept in step by apply so counts need no join.
    deck BLOB,
    studyable INTEGER NOT NULL DEFAULT 0,
    due INTEGER,
    last_review INTEGER,
    reps INTEGER NOT NULL DEFAULT 0,
    lapses INTEGER NOT NULL DEFAULT 0,
    stability REAL,
    difficulty REAL,
    stability_fast REAL,
    PRIMARY KEY (card, key)
) STRICT, WITHOUT ROWID;

CREATE INDEX prompts_to_study ON prompts (due, card, ord) WHERE active = 1 AND studyable = 1;
CREATE INDEX prompts_to_study_by_deck ON prompts (deck, due, card, ord) WHERE active = 1 AND studyable = 1;
";

/// Version 2: each card's rendered HTML. Device-local, derived from the card
/// and the renderer version, so it is left out of snapshots and never shared.
const V2: &str = "
CREATE TABLE rendered (
    card BLOB PRIMARY KEY,
    version INTEGER NOT NULL,
    front TEXT NOT NULL,
    back TEXT NOT NULL,
    extra TEXT NOT NULL,
    -- JSON list of HTML strings.
    choices TEXT NOT NULL,
    -- JSON list of cloze numbers the renderer couldn't hide.
    unhideable TEXT NOT NULL
) STRICT;
";

/// Counts sync keeps between sessions; see `sync_counts.rs`.
const V3: &str = "
CREATE TABLE sync_counts (
    key TEXT PRIMARY KEY,
    count INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
";

/// Switch the file to write-ahead logging. SQLite refuses the switch at once,
/// without waiting, while another program opening the same new file holds
/// the lock, so retry in short steps for as long as any write would wait.
/// Counting steps rather than reading a clock keeps this working on the web,
/// where one connection means it is never busy.
fn use_wal(conn: &Connection) -> Result<()> {
    const STEP: Duration = Duration::from_millis(5);
    let mut tries = BUSY_TIMEOUT.as_millis() / STEP.as_millis();
    loop {
        match conn.pragma_update_and_check(None, "journal_mode", "WAL", |_| Ok(())) {
            Err(rusqlite::Error::SqliteFailure(e, _)) if e.code == ErrorCode::DatabaseBusy && tries > 0 => {
                tries -= 1;
                std::thread::sleep(STEP);
            }
            done => return Ok(done?),
        }
    }
}

/// Version 5: the reviews undone (`Op::Retract`), by the review's event id.
/// A retraction may arrive before its review; folding a prompt leaves out
/// every review listed here. Projection only, rebuilt with it; a file from
/// before holds no retractions, so it starts empty.
const V5: &str = "
CREATE TABLE retracted (
    device BLOB NOT NULL,
    seq INTEGER NOT NULL,
    PRIMARY KEY (device, seq)
) STRICT, WITHOUT ROWID;
";

/// Version 6: each deck's code language, for new code blocks (a file from
/// before has no deck with one, so every deck starts with none); and a card
/// that synced before its deck is no longer studyable until the deck arrives
/// (apply keeps this from now on; this sets the cards already stored).
const V6: &str = "
ALTER TABLE decks ADD COLUMN code_language TEXT NOT NULL DEFAULT '';
UPDATE prompts SET studyable = 0
  WHERE studyable = 1 AND NOT EXISTS (SELECT 1 FROM decks d WHERE d.id = prompts.deck);
";

/// Version 7: course data. Each deck's assessment dates (a JSON list,
/// empty for none) and nice-to-learn mark; each card's mark and the time it
/// was added (the wall time of its first change, the smallest seen; a file
/// from before works it out from its events). Each prompt carries its card's
/// added time and whether it is nice to learn (its card's mark or its
/// deck's), so today's reads take each side's due prompts in due order from
/// one covering index and stop at a limit. And the settings that sync,
/// by name, each value JSON text (projection, rebuilt with it). And each
/// prompt's first answer marked (its earliest review not undone), so how
/// long new prompts take reads from a small index.
const V7: &str = "
ALTER TABLE decks ADD COLUMN assessments TEXT NOT NULL DEFAULT '[]';
ALTER TABLE decks ADD COLUMN nice INTEGER NOT NULL DEFAULT 0;
ALTER TABLE cards ADD COLUMN nice INTEGER NOT NULL DEFAULT 0;
ALTER TABLE cards ADD COLUMN added INTEGER NOT NULL DEFAULT 0;
ALTER TABLE prompts ADD COLUMN nice INTEGER NOT NULL DEFAULT 0;
ALTER TABLE prompts ADD COLUMN added INTEGER NOT NULL DEFAULT 0;
CREATE INDEX prompts_for_today ON prompts (nice, due, card, ord, added, deck) WHERE active = 1 AND studyable = 1;
CREATE TABLE settings (
    name TEXT PRIMARY KEY,
    value TEXT NOT NULL
) STRICT;
ALTER TABLE reviews ADD COLUMN first INTEGER NOT NULL DEFAULT 0;
CREATE INDEX first_answers ON reviews (at) WHERE first = 1;
";

/// Version 8: decks inside decks (decisions 112 to 118). A deck's parent and
/// archived flag as written, and a collection's archived flag; then where
/// each deck really sits, worked out from them by `tree::settle`: its
/// parent after the loop rule, its top deck's collection, its key in tree
/// order, and whether it is hidden. And when each deck and card was last
/// changed, and each card last answered, to sort decks by (decision 120).
const V8: &str = "
ALTER TABLE decks ADD COLUMN parent BLOB;
ALTER TABLE decks ADD COLUMN archived INTEGER NOT NULL DEFAULT 0;
ALTER TABLE decks ADD COLUMN tree_parent BLOB;
ALTER TABLE decks ADD COLUMN tree_collection BLOB;
ALTER TABLE decks ADD COLUMN path_key BLOB NOT NULL DEFAULT x'';
ALTER TABLE decks ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0;
ALTER TABLE collections ADD COLUMN archived INTEGER NOT NULL DEFAULT 0;
CREATE INDEX decks_by_parent ON decks (parent) WHERE parent IS NOT NULL;
CREATE INDEX decks_by_tree_parent ON decks (tree_parent) WHERE tree_parent IS NOT NULL;
ALTER TABLE decks ADD COLUMN edited INTEGER NOT NULL DEFAULT 0;
ALTER TABLE cards ADD COLUMN edited INTEGER NOT NULL DEFAULT 0;
ALTER TABLE cards ADD COLUMN studied INTEGER;
CREATE INDEX cards_by_deck_edited ON cards (deck, edited);
CREATE INDEX cards_by_deck_studied ON cards (deck, studied) WHERE studied IS NOT NULL;
";

/// Version 9: the delete each deleted row was last part of, so Recently
/// deleted groups what one delete took exactly. Rows deleted before have
/// none and are grouped by device and time, as they were. And tree-order
/// keys are worked out again, as very deep ones now keep their order.
const V9: &str = "ALTER TABLE collections ADD COLUMN delete_batch TEXT;
    ALTER TABLE decks ADD COLUMN delete_batch TEXT;
    ALTER TABLE cards ADD COLUMN delete_batch TEXT;";

/// Version 10: importing (Phase 9). Where an imported card came from and
/// the version of it the card last took, and the latest of the source's
/// answer times it has taken in, so a file can come in again; indexed by
/// source, deleted cards included, so a card deleted here is never brought
/// back.
const V10: &str = "
ALTER TABLE cards ADD COLUMN source TEXT;
ALTER TABLE cards ADD COLUMN source_version INTEGER;
ALTER TABLE cards ADD COLUMN source_answers INTEGER;
CREATE INDEX cards_by_source ON cards (source) WHERE source IS NOT NULL;
";

/// Version 11: the local API (Phase 10). A card written by an assistant
/// waits as a draft, and an assistant's change waits beside its card, each
/// as JSON (`NULL` for none); and each row's number for AnkiConnect tools
/// ([`crate::ids::api_id`]), worked out from its id when the row is made,
/// indexed for lookup. A deck's progress counts leave drafts out, so their
/// index does too.
const V11: &str = "
ALTER TABLE cards ADD COLUMN draft TEXT;
ALTER TABLE cards ADD COLUMN suggestion TEXT;
ALTER TABLE collections ADD COLUMN api_id INTEGER;
ALTER TABLE decks ADD COLUMN api_id INTEGER;
ALTER TABLE cards ADD COLUMN api_id INTEGER;
CREATE INDEX collections_by_api_id ON collections (api_id);
CREATE INDEX decks_by_api_id ON decks (api_id);
CREATE INDEX cards_by_api_id ON cards (api_id);
CREATE INDEX cards_waiting ON cards (deck) WHERE live = 1 AND (draft IS NOT NULL OR suggestion IS NOT NULL);
DROP INDEX cards_by_progress;
CREATE INDEX cards_by_progress ON cards (deck, suspended, progress) WHERE live = 1 AND draft IS NULL;
";

/// Version 12, for Rewind: changes indexed by clock (the stored keys sort
/// in clock order), so the points, a preview and the changes after a point
/// never read the whole log; and by what each is about, read from its body
/// (`rewind::TARGET`), so one entity's or setting's changes are read alone.
fn v12() -> String {
    format!(
        "CREATE INDEX events_by_clock ON events (hlc);
         CREATE INDEX events_by_target ON events ({}, hlc);",
        super::rewind::TARGET
    )
}

/// Version 13: when each stored file no card names was first seen unused
/// here, and which were removed here and wait for sync to mark them in the
/// folder. This device's own, like `sync_counts`: never synced or exported.
const V13: &str = "CREATE TABLE media_unused_since (
    name TEXT PRIMARY KEY,
    day INTEGER NOT NULL,
    removed INTEGER NOT NULL DEFAULT 0
) WITHOUT ROWID;";

/// Version 14: each prompt's strong spans, for mastered over time (see
/// `stats.rs`), kept by every refold. Local like `rendered`: projection,
/// never synced.
const V14: &str = "CREATE TABLE strong_spans (
    card BLOB NOT NULL,
    key TEXT NOT NULL,
    from_ms INTEGER NOT NULL,
    to_ms INTEGER NOT NULL
);
CREATE INDEX strong_spans_by_prompt ON strong_spans (card, key);";

/// Version 4: each card's progress (`new`, `learning` or `mastered`), kept
/// on the card with counts of its prompts (asked, reviewed, strong) that
/// triggers step up or down for each prompt row that changes, so a card
/// with thousands of clozes costs no more per prompt than one with two (a
/// card's row is always written before its prompts, so it starts at zero),
/// and counting a deck's cards by progress reads an index rather than every
/// prompt; and
/// reviews indexed by time, for the day's count; and an index of live cards'
/// text, built of three-character pieces so any part of a word (or of code)
/// is found, kept by triggers on `cards`. It holds `cards` rowids, which
/// `VACUUM` keeps for a table like this. The text index is rewritten only
/// when a card's text or liveness really changes: a review or a suspend
/// writes `live` back unchanged, and must not re-index the whole card. All
/// are projection only, rebuilt with it.
fn v4() -> String {
    format!(
        "ALTER TABLE cards ADD COLUMN progress TEXT NOT NULL DEFAULT 'new';
         {COUNT_COLUMNS}
         CREATE INDEX cards_by_progress ON cards (deck, suspended, progress) WHERE live = 1;
         CREATE INDEX cards_by_state ON cards (progress, deck, id) WHERE live = 1;
         CREATE INDEX reviews_by_time ON reviews (at);
         CREATE VIRTUAL TABLE card_text USING fts5(
           front, back, extra, content = 'cards', content_rowid = 'rowid',
           tokenize = 'trigram case_sensitive 0 remove_diacritics 1'
         );
         INSERT INTO card_text (rowid, front, back, extra)
           SELECT rowid, front, back, extra FROM cards WHERE live = 1;
         CREATE TRIGGER card_text_on_insert AFTER INSERT ON cards WHEN NEW.live = 1 BEGIN
           INSERT INTO card_text (rowid, front, back, extra) VALUES (NEW.rowid, NEW.front, NEW.back, NEW.extra);
         END;
         CREATE TRIGGER card_text_on_delete AFTER DELETE ON cards WHEN OLD.live = 1 BEGIN
           INSERT INTO card_text (card_text, rowid, front, back, extra)
             VALUES ('delete', OLD.rowid, OLD.front, OLD.back, OLD.extra);
         END;
         {}",
        counted()
    )
}

/// The counts of its prompts a card keeps.
const COUNT_COLUMNS: &str = "ALTER TABLE cards ADD COLUMN asked INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE cards ADD COLUMN reviewed INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE cards ADD COLUMN strong INTEGER NOT NULL DEFAULT 0;";

/// SQL that works out every card's counts and progress, and makes the
/// triggers that keep them, and the text index, in step from then on.
fn counted() -> String {
    let [asked, reviewed, strong] = super::state::counts_of("p");
    let [new_asked, new_reviewed, new_strong] = super::state::counts_of("NEW");
    let [old_asked, old_reviewed, old_strong] = super::state::counts_of("OLD");
    let progress = super::state::PROGRESS;
    let add = format!(
        "UPDATE cards SET asked = asked + {new_asked}, reviewed = reviewed + {new_reviewed},
           strong = strong + {new_strong} WHERE id = NEW.card;
         UPDATE cards SET progress = ({progress}) WHERE id = NEW.card AND progress IS NOT ({progress});"
    );
    let take = format!(
        "UPDATE cards SET asked = asked - {old_asked}, reviewed = reviewed - {old_reviewed},
           strong = strong - {old_strong} WHERE id = OLD.card;
         UPDATE cards SET progress = ({progress}) WHERE id = OLD.card AND progress IS NOT ({progress});"
    );
    format!(
        "UPDATE cards SET
           asked = (SELECT COUNT(*) FROM prompts p WHERE p.card = cards.id AND {asked}),
           reviewed = (SELECT COUNT(*) FROM prompts p WHERE p.card = cards.id AND {reviewed}),
           strong = (SELECT COUNT(*) FROM prompts p WHERE p.card = cards.id AND {strong});
         UPDATE cards SET progress = ({progress});
         CREATE TRIGGER progress_on_prompt_insert AFTER INSERT ON prompts BEGIN {add} END;
         CREATE TRIGGER progress_on_prompt_update
           AFTER UPDATE OF card, active, last_review, stability ON prompts BEGIN {take} {add} END;
         CREATE TRIGGER progress_on_prompt_delete AFTER DELETE ON prompts BEGIN {take} END;
         CREATE TRIGGER card_text_on_update AFTER UPDATE OF front, back, extra, live ON cards
           WHEN OLD.live IS NOT NEW.live OR OLD.front IS NOT NEW.front
             OR OLD.back IS NOT NEW.back OR OLD.extra IS NOT NEW.extra BEGIN
           INSERT INTO card_text (card_text, rowid, front, back, extra)
             SELECT 'delete', OLD.rowid, OLD.front, OLD.back, OLD.extra WHERE OLD.live = 1;
           INSERT INTO card_text (rowid, front, back, extra)
             SELECT NEW.rowid, NEW.front, NEW.back, NEW.extra WHERE NEW.live = 1;
         END;"
    )
}

/// The file's schema version, or an error if a newer Kata has written it.
fn version_of(conn: &Connection) -> Result<u32> {
    let found: u32 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if found > SCHEMA_VERSION {
        return Err(CoreError::NewerSchema { found, supported: SCHEMA_VERSION });
    }
    Ok(found)
}

/// Whether the cards of a version 4 file or later keep no counts, as the
/// first builds of version 4 left them: they worked a card's progress out
/// from all its prompts each time.
fn lacks_counts(conn: &Connection) -> Result<bool> {
    let counts: u32 = conn.query_row(
        "SELECT COUNT(*) FROM pragma_table_info('cards') WHERE name IN ('asked', 'reviewed', 'strong')",
        [],
        |row| row.get(0),
    )?;
    Ok(counts == 0)
}

/// Give such a file the counts and triggers every other has. Its version
/// says nothing of this, so it is told by the columns, and read again under
/// the write lock as another program may have mended or upgraded it
/// meanwhile.
fn add_counts(conn: &mut Connection) -> Result<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    version_of(&tx)?;
    if lacks_counts(&tx)? {
        tx.execute_batch(&format!(
            "DROP TRIGGER IF EXISTS progress_on_prompt_insert;
             DROP TRIGGER IF EXISTS progress_on_prompt_update;
             DROP TRIGGER IF EXISTS progress_on_prompt_delete;
             DROP TRIGGER IF EXISTS card_text_on_update;
             {COUNT_COLUMNS}
             {}",
            counted()
        ))?;
    }
    tx.commit()?;
    Ok(())
}

/// Checks the schema version and creates the schema in a new database.
/// A database from a newer Kata is refused before anything is written.
pub(crate) fn prepare(conn: &mut Connection) -> Result<()> {
    let found = version_of(conn)?;
    use_wal(conn)?;
    // FULL syncs every commit, so an operating system crash can't lose a
    // review the app already showed as saved. It costs about 0.04 ms a review.
    // Apple's stronger `fullfsync` (against power loss) costs about 6 ms, over
    // the review budget, so it is not used.
    conn.pragma_update(None, "synchronous", "FULL")?;
    // Today's view counts every prompt it could ask from one index, about
    // 3 MB for 35,000 cards. SQLite's default 2 MB page cache can't keep it,
    // so each count read it from the file again (about 1 ms); 8 MB keeps it.
    // Pages are taken only as they are read, so a small library uses less.
    conn.pragma_update(None, "cache_size", -8_000)?;
    // Within a transaction each write keeps an undo copy of the pages it
    // changes; by default that copy goes to a temporary file, which was two
    // thirds of applying a large sync (2.7 times slower). In memory, it is
    // bounded by one statement's changes.
    conn.pragma_update(None, "temp_store", "MEMORY")?;
    if found >= 4 && lacks_counts(conn)? {
        add_counts(conn)?;
    }
    if found < SCHEMA_VERSION {
        upgrade(conn)?;
    }
    Ok(())
}

/// Bring the file up a version at a time. A version 1 file gains the
/// rendered table empty; its cards render on read until re-rendered. A
/// version 2 file gains the sync counts table empty. A version 3 file
/// gains each card's progress, worked out from its prompts. A version 4
/// file gains the empty table of retractions. A version 5 file gains each
/// deck's code language, empty, and stops offering cards still waiting for
/// their deck. A version 6 file gains course data, nothing marked and no
/// dates, each card's added time worked out from its events. Take the write lock first and read the version again: another program opening
/// the file at the same moment may have upgraded it, perhaps further than
/// this build knows.
fn upgrade(conn: &mut Connection) -> Result<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // Refused, dropping the transaction leaves the file untouched.
    let found = version_of(&tx)?;
    if found == SCHEMA_VERSION {
        return Ok(());
    }
    if found < 1 {
        tx.execute_batch(V1)?;
    }
    if found < 2 {
        tx.execute_batch(V2)?;
    }
    if found < 3 {
        tx.execute_batch(V3)?;
    }
    if found < 4 {
        tx.execute_batch(&v4())?;
    }
    if found < 5 {
        tx.execute_batch(V5)?;
    }
    if found < 6 {
        tx.execute_batch(V6)?;
    }
    if found < 7 {
        tx.execute_batch(V7)?;
        if found >= 1 {
            super::apply::work_out_added(&tx)?;
            super::apply::mark_first_answers(&tx)?;
        }
    }
    if found < 8 {
        tx.execute_batch(V8)?;
        if found >= 1 {
            super::tree::settle_all(&tx)?;
            super::apply::work_out_times(&tx)?;
        }
    }
    if found < 9 {
        tx.execute_batch(V9)?;
        if found == 8 {
            // Tree-order keys past their size limit now carry their depth,
            // and a change of only ignored fields no longer counts as one.
            super::tree::settle_all(&tx)?;
            tx.execute_batch("UPDATE decks SET edited = 0")?;
            super::apply::work_out_times(&tx)?;
        }
    }
    if found < 10 {
        tx.execute_batch(V10)?;
    }
    if found < 11 {
        tx.execute_batch(V11)?;
        if found >= 1 {
            super::apply::fill_api_ids(&tx)?;
        }
    }
    if found < 12 {
        tx.execute_batch(&v12())?;
    }
    if found < 13 {
        tx.execute_batch(V13)?;
    }
    if found < 14 {
        tx.execute_batch(V14)?;
        if found >= 1 {
            let scheduler = crate::scheduler::Scheduler::new(crate::scheduler::DEFAULT_RETENTION)?;
            super::stats::fill_spans(&tx, &scheduler)?;
        }
    }
    // Last, on the whole schema: refreshing prompts writes every column a
    // prompt carries now.
    if found == 1 {
        reask_clozes(&tx)?;
    }
    tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    tx.commit()?;
    Ok(())
}

/// Version 2 counts clozes by the renderer's rules: an unclosed opener, or
/// the outer one of two nested, is text. A version 1 file asked those too,
/// so bring every cloze card's prompts in line, keeping the history of any
/// it no longer asks.
fn reask_clozes(tx: &Connection) -> Result<()> {
    let cards: Vec<uuid::Uuid> = tx
        .prepare("SELECT id FROM cards WHERE kind = 'cloze'")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for card in cards {
        super::apply::refresh_card_prompts(tx, card)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Found by the final review: with `NORMAL`, an operating system crash
    /// loses commits the app already reported as saved.
    #[test]
    fn every_commit_is_synced_to_disk() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = Connection::open(dir.path().join("library.kata")).unwrap();
        prepare(&mut conn).unwrap();
        let level: u32 = conn.pragma_query_value(None, "synchronous", |r| r.get(0)).unwrap();
        assert_eq!(level, 2, "2 is FULL");
    }

    /// Another program may upgrade the file between the version check and
    /// the write lock. If that program is a newer Kata, refuse the file and
    /// leave its version alone.
    #[test]
    fn a_file_upgraded_by_a_newer_kata_meanwhile_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = Connection::open(dir.path().join("library.kata")).unwrap();
        prepare(&mut conn).unwrap();
        conn.pragma_update(None, "user_version", SCHEMA_VERSION + 1).unwrap();
        for change in [upgrade, add_counts] {
            let refused = change(&mut conn);
            assert!(matches!(refused, Err(CoreError::NewerSchema { .. })), "{refused:?}");
        }
        let version: u32 = conn.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(version, SCHEMA_VERSION + 1);
    }

    /// SQLite's memory statistics take one process-wide lock on every
    /// allocation, so threads that each hold their own library wait on each
    /// other. Nothing reads those statistics; `.cargo/config.toml` turns them
    /// off in every build, as SQLite's recommended options advise.
    #[test]
    fn sqlite_is_built_without_memory_statistics() {
        let conn = Connection::open_in_memory().unwrap();
        let options: Vec<String> = conn
            .prepare("PRAGMA compile_options")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert!(options.iter().any(|o| o == "DEFAULT_MEMSTATUS=0"), "{options:?}");
    }
}
