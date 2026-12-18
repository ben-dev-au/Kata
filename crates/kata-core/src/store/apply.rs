// SPDX-License-Identifier: AGPL-3.0-or-later
//! Applying one event to the projection (the typed tables).
//!
//! Local commands and remote events take this same path. Every rule here is
//! independent of the order events arrive in, which is what makes devices converge.

use std::collections::HashSet;

use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use super::codec::{
    card_field_value, collection_field_value, deck_field_value, grade_from_rating, hlc_from_key, hlc_key,
    ignored_deck_field, kind_from_text, mode_text, prompt_ord,
};
use super::tree;
use crate::clock::Hlc;
use crate::error::{CoreError, Result};
use crate::event::{CardField, CollectionField, DeckField, EntityRef, Event, Op, Review, SourceMark};
use crate::ids::{CardId, DeviceId, EventId, PromptKey, api_id};
use crate::prompts::prompt_keys;
use crate::scheduler::{PromptSchedule, ReviewEntry, Scheduler};

/// SQL for "deck `d` is live": its own state, or any live card still in it.
/// A card added on another device to a deck deleted here brings the deck back.
pub(crate) const DECK_IS_LIVE: &str =
    "(d.live = 1 OR EXISTS (SELECT 1 FROM cards c WHERE c.deck = d.id AND c.live = 1))";

/// The tables that hold entities.
#[derive(Clone, Copy)]
pub(crate) enum Table {
    Collections,
    Decks,
    Cards,
}

impl Table {
    pub(crate) const fn of(target: EntityRef) -> (Self, Uuid) {
        match target {
            EntityRef::Collection(id) => (Self::Collections, id.as_uuid()),
            EntityRef::Deck(id) => (Self::Decks, id.as_uuid()),
            EntityRef::Card(id) => (Self::Cards, id.as_uuid()),
        }
    }

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Collections => "collections",
            Self::Decks => "decks",
            Self::Cards => "cards",
        }
    }
}

/// The entity an op changes. A review changes its card; a retraction
/// changes none (it only takes a review out of folding, whenever it comes).
pub(crate) fn target(op: &Op) -> Option<(Table, Uuid)> {
    Some(match op {
        Op::SetCollection { id, .. } => (Table::Collections, id.as_uuid()),
        Op::SetDeck { id, .. } => (Table::Decks, id.as_uuid()),
        Op::SetCard { id, .. } => (Table::Cards, id.as_uuid()),
        Op::Delete { target, .. } => Table::of(*target),
        Op::Review(review) => (Table::Cards, review.prompt.card.as_uuid()),
        Op::Retract { .. } | Op::Setting { .. } => return None,
    })
}

/// The latest clock reading of any change or delete to an entity.
pub(crate) fn entity_clock(conn: &Connection, table: Table, id: Uuid) -> Result<Option<Hlc>> {
    let sql = format!("SELECT touch, deleted FROM {} WHERE id = ?1", table.name());
    // Keys sort as their clocks do, so the larger key is the later reading.
    let latest: Option<Option<Vec<u8>>> = conn
        .prepare_cached(&sql)?
        .query_row(params![id], |r| Ok(r.get::<_, Option<Vec<u8>>>(0)?.max(r.get(1)?)))
        .optional()?;
    latest.flatten().map(|key| hlc_from_key(&key)).transpose()
}

/// The prompts and cards a batch's answers touched, folded and refreshed
/// once each when the batch ends ([`finish`]), however many answers each
/// had: a fold reads every stored answer, so folding after each one costs
/// the square of a long history.
#[derive(Default)]
pub(crate) struct Pending {
    folds: HashSet<(Uuid, PromptKey)>,
    cards: HashSet<Uuid>,
}

impl Pending {
    fn answered(&mut self, card: Uuid, key: PromptKey) {
        self.folds.insert((card, key));
        self.cards.insert(card);
    }
}

/// Folds each prompt the batch answered, then brings each card it
/// answered up to date: when it was last answered, the copies on its
/// prompts, and its deck.
pub(crate) fn finish(conn: &Connection, scheduler: &Scheduler, pending: Pending) -> Result<()> {
    let mut folds: Vec<_> = pending.folds.into_iter().collect();
    folds.sort_unstable();
    for (card, key) in folds {
        refold(conn, scheduler, CardId::from_uuid(card), key)?;
    }
    let mut cards: Vec<_> = pending.cards.into_iter().collect();
    cards.sort_unstable();
    for card in cards {
        mark_studied(conn, card)?;
        copy_card_to_prompts(conn, card)?;
        tree::settle_card_deck(conn, card, None)?;
    }
    Ok(())
}

/// Applies one event. An answer's fold waits in `pending` for [`finish`].
pub(crate) fn apply_event(conn: &Connection, event: &Event, pending: &mut Pending) -> Result<()> {
    let hlc = hlc_key(&event.hlc);
    match &event.op {
        Op::SetCollection { id, fields } => set_collection(conn, id.as_uuid(), fields, &hlc),
        Op::SetDeck { id, fields } => set_deck(conn, id.as_uuid(), fields, &hlc, event.hlc.wall_ms),
        Op::SetCard { id, fields } => {
            let id = id.as_uuid();
            // A card leaving a deleted deck can let it go, which moves what
            // is inside it.
            let old_deck = if fields.iter().any(|f| matches!(f, CardField::Deck(_))) {
                card_deck(conn, id)?
            } else {
                None
            };
            touch(conn, Table::Cards, id, &hlc)?;
            for field in fields {
                match field {
                    CardField::Source(mark) => set_source(conn, id, mark, &hlc)?,
                    CardField::SourceAnswers(at) => raise_source_answers(conn, id, *at)?,
                    CardField::Added(at) => {
                        set_field(conn, Table::Cards, id, "added", &Value::Integer((*at).max(1)), &hlc)?;
                    }
                    _ => set_field(conn, Table::Cards, id, field.name(), &card_field_value(field)?, &hlc)?,
                }
            }
            mark_card_times(conn, id, event.hlc.wall_ms)?;
            refresh_live(conn, Table::Cards, id)?;
            refresh_card_prompts(conn, id)?;
            tree::settle_card_deck(conn, id, old_deck)
        }
        Op::Delete { target, batch } => {
            let (table, id) = Table::of(*target);
            let arrived = matches!(table, Table::Decks) && !has_row(conn, table, id)?;
            mark_deleted(conn, table, id, &hlc, batch.as_ref())?;
            if !matches!(table, Table::Collections) {
                mark_edited(conn, table, id, event.hlc.wall_ms)?;
            }
            refresh_live(conn, table, id)?;
            if arrived {
                deck_arrived(conn, id)?;
            }
            match table {
                Table::Cards => {
                    copy_card_to_prompts(conn, id)?;
                    tree::settle_card_deck(conn, id, None)
                }
                Table::Decks => tree::settle(conn, &[id]),
                Table::Collections => tree::settle_collection(conn, id),
            }
        }
        Op::Review(review) => {
            let card = review.prompt.card.as_uuid();
            insert_review(conn, event.id, review)?;
            touch(conn, Table::Cards, card, &hlc)?;
            refresh_live(conn, Table::Cards, card)?;
            pending.answered(card, review.prompt.key);
            Ok(())
        }
        Op::Setting { name, value } if name == super::rewind::REWINDS => apply_rewinds(conn, value, &hlc),
        Op::Setting { name, value } => {
            if claim(conn, SETTING_ENTITY, name, &hlc)? {
                conn.prepare_cached(
                    "INSERT INTO settings (name, value) VALUES (?1, ?2)
                     ON CONFLICT (name) DO UPDATE SET value = excluded.value",
                )?
                .execute(params![name, value])?;
            }
            Ok(())
        }
        Op::Retract { review } => {
            conn.prepare_cached("INSERT OR IGNORE INTO retracted (device, seq) VALUES (?1, ?2)")?
                .execute(params![review.device.as_uuid(), seq_value(review.seq)?])?;
            // Its review may not have arrived yet; folding leaves it out
            // whenever it does.
            let reviewed: Option<(Uuid, String)> = conn
                .prepare_cached("SELECT card, key FROM reviews WHERE device = ?1 AND seq = ?2")?
                .query_row(params![review.device.as_uuid(), seq_value(review.seq)?], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })
                .optional()?;
            let Some((card, key)) = reviewed else { return Ok(()) };
            let key =
                key.parse().map_err(|_| CoreError::InvalidInput(format!("stored prompt key {key:?}")))?;
            pending.answered(card, key);
            Ok(())
        }
    }
}

/// A collection's change. Archiving it, or it coming or going, moves where
/// its decks sit.
fn set_collection(conn: &Connection, id: Uuid, fields: &[CollectionField], hlc: &[u8]) -> Result<()> {
    let was_live = live(conn, Table::Collections, id)?;
    touch(conn, Table::Collections, id, hlc)?;
    for field in fields {
        set_field(conn, Table::Collections, id, field.name(), &collection_field_value(field), hlc)?;
    }
    refresh_live(conn, Table::Collections, id)?;
    if fields.iter().any(|f| matches!(f, CollectionField::Archived(_)))
        || was_live != live(conn, Table::Collections, id)?
    {
        tree::settle_collection(conn, id)?;
    }
    Ok(())
}

/// A deck's change.
fn set_deck(conn: &Connection, id: Uuid, fields: &[DeckField], hlc: &[u8], wall_ms: i64) -> Result<()> {
    // An ignored field claims no clock, so it never stops a later
    // change. A change of nothing but ignored fields is no change at
    // all, so it never brings back a deck deleted before it.
    let kept: Vec<&DeckField> = fields.iter().filter(|f| !ignored_deck_field(f)).collect();
    if kept.is_empty() && !fields.is_empty() {
        return Ok(());
    }
    let arrived = !has_row(conn, Table::Decks, id)?;
    let was_live = live(conn, Table::Decks, id)?;
    touch(conn, Table::Decks, id, hlc)?;
    for field in kept {
        set_field(conn, Table::Decks, id, field.name(), &deck_field_value(field)?, hlc)?;
    }
    if fields.iter().any(|f| matches!(f, DeckField::Nice(_))) {
        copy_deck_mark(conn, id)?;
    }
    mark_edited(conn, Table::Decks, id, wall_ms)?;
    refresh_live(conn, Table::Decks, id)?;
    // Where it sits, and so everything inside it, follows its name,
    // parent, collection, archived flag and whether it is live.
    if arrived
        || was_live != live(conn, Table::Decks, id)?
        || fields.iter().any(|f| {
            matches!(
                f,
                DeckField::Name(_) | DeckField::Parent(_) | DeckField::Collection(_) | DeckField::Archived(_)
            )
        })
    {
        tree::settle(conn, &[id])?;
    }
    if arrived { deck_arrived(conn, id) } else { Ok(()) }
}

/// Makes sure the row exists and raises its latest-activity clock.
fn touch(conn: &Connection, table: Table, id: Uuid, hlc: &[u8]) -> Result<()> {
    let sql = format!(
        "INSERT INTO {t} (id, touch, api_id) VALUES (?1, ?2, ?3)
         ON CONFLICT (id) DO UPDATE SET touch = excluded.touch
         WHERE {t}.touch IS NULL OR excluded.touch > {t}.touch",
        t = table.name()
    );
    conn.prepare_cached(&sql)?.execute(params![id, hlc, api_id(&id)])?;
    Ok(())
}

/// Whether the entity is live now (its own state; a deck's cards aside).
fn live(conn: &Connection, table: Table, id: Uuid) -> Result<bool> {
    let sql = format!("SELECT live FROM {} WHERE id = ?1", table.name());
    Ok(conn.prepare_cached(&sql)?.query_row(params![id], |r| r.get(0)).optional()?.unwrap_or(false))
}

/// The deck a card is in now, if any.
fn card_deck(conn: &Connection, card: Uuid) -> Result<Option<Uuid>> {
    Ok(conn
        .prepare_cached("SELECT deck FROM cards WHERE id = ?1")?
        .query_row(params![card], |r| r.get(0))
        .optional()?
        .flatten())
}

/// Whether the entity has a row yet. Rows are never removed, so once there
/// it stays.
fn has_row(conn: &Connection, table: Table, id: Uuid) -> Result<bool> {
    let sql = format!("SELECT EXISTS (SELECT 1 FROM {} WHERE id = ?1)", table.name());
    Ok(conn.prepare_cached(&sql)?.query_row(params![id], |r| r.get(0))?)
}

/// A deck's first change has arrived: cards that synced before it can now
/// be studied.
fn deck_arrived(conn: &Connection, deck: Uuid) -> Result<()> {
    let cards: Vec<Uuid> = conn
        .prepare_cached("SELECT id FROM cards WHERE deck = ?1 AND live = 1")?
        .query_map(params![deck], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for card in cards {
        copy_card_to_prompts(conn, card)?;
    }
    Ok(())
}

/// Gives every row made before schema 11 its number for AnkiConnect tools.
pub(crate) fn fill_api_ids(conn: &Connection) -> Result<()> {
    for table in ["collections", "decks", "cards"] {
        let ids: Vec<Uuid> = conn
            .prepare(&format!("SELECT id FROM {table} WHERE api_id IS NULL"))?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let mut set = conn.prepare(&format!("UPDATE {table} SET api_id = ?2 WHERE id = ?1"))?;
        for id in ids {
            set.execute(params![id, api_id(&id)])?;
        }
    }
    Ok(())
}

/// Makes sure the row exists and raises its latest-delete clock.
/// Marks a row deleted at `hlc`, keeping the delete it was part of with the
/// latest delete.
fn mark_deleted(
    conn: &Connection,
    table: Table,
    id: Uuid,
    hlc: &[u8],
    batch: Option<&EventId>,
) -> Result<()> {
    let sql = format!(
        "INSERT INTO {t} (id, deleted, delete_batch, api_id) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (id) DO UPDATE SET deleted = excluded.deleted, delete_batch = excluded.delete_batch
         WHERE {t}.deleted IS NULL OR excluded.deleted > {t}.deleted",
        t = table.name()
    );
    conn.prepare_cached(&sql)?.execute(params![id, hlc, batch.map(ToString::to_string), api_id(&id)])?;
    Ok(())
}

/// Settings keep their clocks in `field_clocks` under this entity, a field
/// a name. Entity ids are 16 bytes, so it is never an entity's.
pub(crate) const SETTING_ENTITY: &[u8] = b"setting";

/// The latest clock reading of a change to a setting.
pub(crate) fn setting_clock(conn: &Connection, name: &str) -> Result<Option<Hlc>> {
    let key: Option<Vec<u8>> = conn
        .prepare_cached("SELECT hlc FROM field_clocks WHERE entity = ?1 AND field = ?2")?
        .query_row(params![SETTING_ENTITY, name], |r| r.get(0))
        .optional()?;
    key.map(|key| hlc_from_key(&key)).transpose()
}

/// The rewinds done are merged, never one list over another: see
/// [`super::rewind::merged_rewinds`]. The list is worked out again from
/// every change to it, in clock order, so devices that got them in another
/// order keep the same list. A list that doesn't read (a newer Kata's)
/// takes over from what came before it, as any later setting would.
fn apply_rewinds(conn: &Connection, value: &str, hlc: &[u8]) -> Result<()> {
    let name = super::rewind::REWINDS;
    claim(conn, SETTING_ENTITY, name, hlc)?;
    let mut changes: Vec<(Vec<u8>, String)> = conn
        .prepare_cached(&format!(
            "SELECT hlc, json_extract(body, '$.op.value') FROM events WHERE {} = 'setting:' || ?1",
            super::rewind::TARGET
        ))?
        .query_map(params![name], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    changes.push((hlc.to_vec(), value.to_owned()));
    changes.sort();
    let mut kept: Option<String> = None;
    for (_, value) in changes {
        kept = Some(match kept {
            None => value,
            Some(kept) => super::rewind::merged_rewinds(&kept, &value).unwrap_or(value),
        });
    }
    if let Some(value) = kept {
        conn.prepare_cached(
            "INSERT INTO settings (name, value) VALUES (?1, ?2)
             ON CONFLICT (name) DO UPDATE SET value = excluded.value",
        )?
        .execute(params![name, value])?;
    }
    Ok(())
}

/// Last write wins: raises the field's clock to `hlc` if it beats it, and
/// says whether it did, so the caller writes the value.
fn claim(conn: &Connection, entity: &[u8], field: &str, hlc: &[u8]) -> Result<bool> {
    let claimed = conn
        .prepare_cached(
            "INSERT INTO field_clocks (entity, field, hlc) VALUES (?1, ?2, ?3)
             ON CONFLICT (entity, field) DO UPDATE SET hlc = excluded.hlc
             WHERE excluded.hlc > field_clocks.hlc",
        )?
        .execute(params![entity, field, hlc])?;
    Ok(claimed == 1)
}

/// Last write wins: writes the value only if this clock beats the field's clock.
fn set_field(
    conn: &Connection,
    table: Table,
    id: Uuid,
    field: &'static str,
    value: &Value,
    hlc: &[u8],
) -> Result<()> {
    if claim(conn, id.as_bytes(), field, hlc)? {
        // `field` is one of the fixed names from the field enums, never user input.
        let sql = format!("UPDATE {} SET {field} = ?2 WHERE id = ?1", table.name());
        conn.prepare_cached(&sql)?.execute(params![id, value])?;
    }
    Ok(())
}

/// Live when there has been activity and no delete since. A card must also be
/// complete: one known only from an edit (its create not yet arrived) isn't live.
/// For decks this is only the deck's own state; [`DECK_IS_LIVE`] adds the rule
/// about live cards.
fn refresh_live(conn: &Connection, table: Table, id: Uuid) -> Result<()> {
    let complete = match table {
        Table::Cards => " AND kind IS NOT NULL AND deck IS NOT NULL",
        Table::Collections | Table::Decks => "",
    };
    let sql = format!(
        "UPDATE {} SET live = (touch IS NOT NULL AND (deleted IS NULL OR touch > deleted){complete}) WHERE id = ?1",
        table.name()
    );
    conn.prepare_cached(&sql)?.execute(params![id])?;
    Ok(())
}

/// Makes the card's active prompts exactly those its current kind and front
/// produce. Prompts no longer produced are kept, inactive, with their history;
/// ones never reviewed are removed. So a prompt row exists exactly when it is
/// asked now or has reviews, whichever fronts this device happened to see.
/// Bring a card's prompts in line with its kind and front, and copy the
/// card's deck and state onto them.
pub(super) fn refresh_card_prompts(conn: &Connection, card: Uuid) -> Result<()> {
    refresh_prompts(conn, card)?;
    copy_card_to_prompts(conn, card)
}

fn refresh_prompts(conn: &Connection, card: Uuid) -> Result<()> {
    let row: Option<(Option<String>, String)> = conn
        .prepare_cached("SELECT kind, front FROM cards WHERE id = ?1")?
        .query_row(params![card], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    let keys = match row {
        Some((Some(kind), front)) => prompt_keys(kind_from_text(&kind)?, &front),
        _ => Vec::new(),
    };
    // Touch only the prompts that change, so an edit that leaves the
    // prompts alone (a suspend, a new back) writes none of them.
    let mut asked: HashSet<String> = conn
        .prepare_cached("SELECT key FROM prompts WHERE card = ?1 AND active = 1")?
        .query_map(params![card], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut activate = conn.prepare_cached(
        "INSERT INTO prompts (card, key, ord, active) VALUES (?1, ?2, ?3, 1)
         ON CONFLICT (card, key) DO UPDATE SET active = 1",
    )?;
    for key in keys {
        let text = key.to_string();
        if !asked.remove(&text) {
            activate.execute(params![card, text, prompt_ord(key)])?;
        }
    }
    let mut retire = conn.prepare_cached("UPDATE prompts SET active = 0 WHERE card = ?1 AND key = ?2")?;
    for key in asked {
        retire.execute(params![card, key])?;
    }
    conn.prepare_cached("DELETE FROM prompts WHERE card = ?1 AND active = 0 AND reps = 0")?
        .execute(params![card])?;
    Ok(())
}

/// Copies the card's deck, whether it can be studied, whether it is nice
/// to learn (its own mark or its deck's) and when it was added onto its
/// prompts. Runs after every change to the card, so the copies always match
/// it. A card can sync before its deck; until the deck's row exists the card
/// is in no deck the app lists, so it can't be studied either.
fn copy_card_to_prompts(conn: &Connection, card: Uuid) -> Result<()> {
    let (deck, studyable, nice, added): (Option<Uuid>, bool, bool, i64) = conn
        .prepare_cached(
            "SELECT k.deck, k.live = 1 AND k.suspended = 0 AND k.draft IS NULL AND EXISTS (SELECT 1 FROM decks d WHERE d.id = k.deck AND d.hidden = 0),
                    k.nice OR COALESCE((SELECT d.nice FROM decks d WHERE d.id = k.deck), 0), k.added
             FROM cards k WHERE k.id = ?1",
        )?
        .query_row(params![card], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
    conn.prepare_cached(
        "UPDATE prompts SET deck = ?2, studyable = ?3, nice = ?4, added = ?5
         WHERE card = ?1 AND (deck IS NOT ?2 OR studyable IS NOT ?3 OR nice IS NOT ?4 OR added IS NOT ?5)",
    )?
    .execute(params![card, deck, studyable, nice, added])?;
    Ok(())
}

/// A deck's nice-to-learn mark changed: copy it onto every prompt in the
/// deck, live or not, as `copy_card_to_prompts` would, so the order changes
/// arrive in never matters.
fn copy_deck_mark(conn: &Connection, deck: Uuid) -> Result<()> {
    conn.prepare_cached(
        "UPDATE prompts SET nice = c.nice
         FROM (SELECT k.id AS card, k.nice OR d.nice AS nice FROM cards k JOIN decks d ON d.id = k.deck
               WHERE k.deck = ?1) AS c
         WHERE prompts.card = c.card AND prompts.nice IS NOT c.nice",
    )?
    .execute(params![deck])?;
    Ok(())
}

/// A card was added when its first change was made: keep the smallest wall
/// time any of its changes carries, whatever order they arrive in. 0 is
/// none yet, so a time of 0 or before is kept as 1: still the smallest,
/// and never read as none.
fn mark_added(conn: &Connection, card: Uuid, wall_ms: i64) -> Result<()> {
    conn.prepare_cached("UPDATE cards SET added = ?2 WHERE id = ?1 AND (added = 0 OR added > ?2)")?
        .execute(params![card, wall_ms.max(1)])?;
    Ok(())
}

/// [`mark_added`] and [`mark_edited`] for a card in one write, as every
/// change to a card needs both. A card whose source said when it was made
/// (`CardField::Added`) keeps that time.
fn mark_card_times(conn: &Connection, card: Uuid, wall_ms: i64) -> Result<()> {
    conn.prepare_cached(
        "UPDATE cards SET added = CASE WHEN (added = 0 OR added > ?2) AND NOT EXISTS
                                         (SELECT 1 FROM field_clocks WHERE entity = ?1 AND field = 'added')
                                       THEN ?2 ELSE added END,
                          edited = MAX(edited, ?3)
         WHERE id = ?1 AND (added = 0 OR added > ?2 OR edited < ?3)",
    )?
    .execute(params![card, wall_ms.max(1), wall_ms])?;
    Ok(())
}

/// An imported card's source and the version of it the card took, as one
/// last-write-wins field.
fn set_source(conn: &Connection, card: Uuid, mark: &SourceMark, hlc: &[u8]) -> Result<()> {
    if claim(conn, card.as_bytes(), "source", hlc)? {
        conn.prepare_cached("UPDATE cards SET source = ?2, source_version = ?3 WHERE id = ?1")?
            .execute(params![card, mark.id, mark.version])?;
    }
    Ok(())
}

/// The latest source answer a card has taken only ever rises: two devices
/// importing the same file can't lower it, so no answer comes in twice.
fn raise_source_answers(conn: &Connection, card: Uuid, at: i64) -> Result<()> {
    conn.prepare_cached(
        "UPDATE cards SET source_answers = ?2 WHERE id = ?1 AND (source_answers IS NULL OR source_answers < ?2)",
    )?
    .execute(params![card, at])?;
    Ok(())
}

/// Raises when the deck or card was last changed: the latest wall time of
/// any change to it, whatever order they arrive in.
fn mark_edited(conn: &Connection, table: Table, id: Uuid, wall_ms: i64) -> Result<()> {
    let sql = format!("UPDATE {} SET edited = ?2 WHERE id = ?1 AND edited < ?2", table.name());
    conn.prepare_cached(&sql)?.execute(params![id, wall_ms])?;
    Ok(())
}

/// Works out when the card was last answered, an answer undone aside.
fn mark_studied(conn: &Connection, card: Uuid) -> Result<()> {
    conn.prepare_cached(&format!(
        "UPDATE cards SET studied = (SELECT MAX(r.at) FROM reviews r INDEXED BY reviews_by_prompt
                                     WHERE r.card = ?1 AND {NOT_RETRACTED})
         WHERE id = ?1"
    ))?
    .execute(params![card])?;
    Ok(())
}

/// For a file from before version 8: when each deck and card was last
/// changed, from the stored changes, and each card last answered.
pub(super) fn work_out_times(conn: &Connection) -> Result<()> {
    let mut last: std::collections::HashMap<(bool, Uuid), i64> = std::collections::HashMap::new();
    {
        let mut stmt = conn.prepare("SELECT body FROM events")?;
        for body in stmt.query_map([], |r| r.get::<_, String>(0))? {
            let event: Event = serde_json::from_str(&body?)?;
            let changed = match event.op {
                // As `set_deck`: a change of only ignored fields is none.
                Op::SetDeck { ref fields, .. }
                    if !fields.is_empty() && fields.iter().all(ignored_deck_field) =>
                {
                    None
                }
                Op::SetDeck { id, .. } | Op::Delete { target: EntityRef::Deck(id), .. } => {
                    Some((true, id.as_uuid()))
                }
                Op::SetCard { id, .. } | Op::Delete { target: EntityRef::Card(id), .. } => {
                    Some((false, id.as_uuid()))
                }
                _ => None,
            };
            if let Some(key) = changed {
                let at = last.entry(key).or_insert(event.hlc.wall_ms);
                *at = (*at).max(event.hlc.wall_ms);
            }
        }
    }
    for ((deck, id), wall_ms) in last {
        mark_edited(conn, if deck { Table::Decks } else { Table::Cards }, id, wall_ms)?;
    }
    conn.execute_batch(&format!(
        "UPDATE cards SET studied = (SELECT MAX(r.at) FROM reviews r WHERE r.card = cards.id AND {NOT_RETRACTED})"
    ))?;
    Ok(())
}

/// For a file from before version 7: each prompt's first answer, as
/// folding marks it (its earliest review not undone, by time then id).
pub(super) fn mark_first_answers(conn: &Connection) -> Result<()> {
    conn.execute_batch(&format!(
        "UPDATE reviews SET first = 1 WHERE (device, seq) IN (
           SELECT device, seq FROM (
             SELECT r.device, r.seq,
                    ROW_NUMBER() OVER (PARTITION BY r.card, r.key ORDER BY r.at, r.device, r.seq) AS n
             FROM reviews r WHERE {NOT_RETRACTED})
           WHERE n = 1)"
    ))?;
    Ok(())
}

/// For a file from before version 7: each card's added time from the
/// changes stored, as applying them would set it, copied onto its prompts.
pub(super) fn work_out_added(conn: &Connection) -> Result<()> {
    let mut first: std::collections::HashMap<Uuid, i64> = std::collections::HashMap::new();
    {
        let mut stmt = conn.prepare("SELECT body FROM events")?;
        for body in stmt.query_map([], |r| r.get::<_, String>(0))? {
            let event: Event = serde_json::from_str(&body?)?;
            if let Op::SetCard { id, .. } = event.op {
                let at = first.entry(id.as_uuid()).or_insert(event.hlc.wall_ms);
                *at = (*at).min(event.hlc.wall_ms);
            }
        }
    }
    for (card, wall_ms) in first {
        mark_added(conn, card, wall_ms)?;
    }
    conn.execute_batch("UPDATE prompts SET added = (SELECT k.added FROM cards k WHERE k.id = prompts.card)")?;
    Ok(())
}

/// SQL for "the review `r` is not retracted".
pub(super) const NOT_RETRACTED: &str =
    "NOT EXISTS (SELECT 1 FROM retracted x WHERE x.device = r.device AND x.seq = r.seq)";

/// Reviews are only ever added; a review already stored is ignored.
fn insert_review(conn: &Connection, id: EventId, review: &Review) -> Result<()> {
    conn.prepare_cached(
        "INSERT OR IGNORE INTO reviews (device, seq, card, key, grade, mode, at, duration)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )?
    .execute(params![
        id.device.as_uuid(),
        seq_value(id.seq)?,
        review.prompt.card.as_uuid(),
        review.prompt.key.to_string(),
        review.grade.rating(),
        mode_text(review.mode),
        review.reviewed_at_ms,
        review.duration_ms,
    ])?;
    Ok(())
}

/// Recomputes one prompt's schedule from all of its reviews not retracted.
/// The fold sorts the reviews itself, so the result doesn't depend on the
/// order they arrived in.
fn refold(conn: &Connection, scheduler: &Scheduler, card: CardId, key: PromptKey) -> Result<()> {
    let key_text = key.to_string();
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT r.device, r.seq, r.grade, r.at FROM reviews r WHERE r.card = ?1 AND r.key = ?2 AND {NOT_RETRACTED}"
    ))?;
    let rows = stmt.query_map(params![card.as_uuid(), key_text], |r| {
        Ok((r.get::<_, Uuid>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?))
    })?;
    let mut entries = Vec::new();
    for row in rows {
        let (device, seq, grade, at) = row?;
        entries.push(ReviewEntry {
            id: EventId {
                device: DeviceId::from_uuid(device),
                seq: u64::try_from(seq)
                    .map_err(|_| CoreError::InvalidInput("stored sequence is negative".into()))?,
            },
            grade: grade_from_rating(grade)?,
            reviewed_at_ms: at,
        });
    }
    let (schedule, spans) = super::stats::fold_spans(scheduler, &entries)?;
    write_schedule(conn, card.as_uuid(), key, &schedule)?;
    super::stats::write_spans(conn, card.as_uuid(), &key_text, &spans)?;
    // The fold's own order: its first review is the prompt's first answer.
    let first = entries.iter().map(|e| (e.reviewed_at_ms, e.id)).min().map(|(_, id)| id);
    let (device, seq) = match first {
        Some(id) => (Some(id.device.as_uuid()), Some(seq_value(id.seq)?)),
        None => (None, None),
    };
    conn.prepare_cached(
        "UPDATE reviews SET first = (device IS ?3 AND seq IS ?4)
         WHERE card = ?1 AND key = ?2 AND first IS NOT (device IS ?3 AND seq IS ?4)",
    )?
    .execute(params![card.as_uuid(), key_text, device, seq])?;
    // With every review undone, a prompt the card doesn't ask keeps no row,
    // as one never reviewed doesn't (`refresh_prompts`).
    conn.prepare_cached("DELETE FROM prompts WHERE card = ?1 AND key = ?2 AND active = 0 AND reps = 0")?
        .execute(params![card.as_uuid(), key_text])?;
    Ok(())
}

/// Writes a prompt's schedule without changing whether it is active. A prompt
/// first seen through a review (its card not yet known) starts inactive.
fn write_schedule(conn: &Connection, card: Uuid, key: PromptKey, s: &PromptSchedule) -> Result<()> {
    let memory = s.memory;
    conn.prepare_cached(
        "INSERT INTO prompts (card, key, ord, active, due, last_review, reps, lapses, stability, difficulty, stability_fast)
         VALUES (?1, ?2, ?3, 0, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         ON CONFLICT (card, key) DO UPDATE SET
           due = excluded.due, last_review = excluded.last_review, reps = excluded.reps,
           lapses = excluded.lapses, stability = excluded.stability, difficulty = excluded.difficulty,
           stability_fast = excluded.stability_fast",
    )?
    .execute(params![
        card,
        key.to_string(),
        prompt_ord(key),
        s.due_ms,
        s.last_review_ms,
        s.reps,
        s.lapses,
        memory.map(|m| f64::from(m.stability)),
        memory.map(|m| f64::from(m.difficulty)),
        memory.map(|m| f64::from(m.stability_fast)),
    ])?;
    Ok(())
}

pub(crate) fn seq_value(seq: u64) -> Result<i64> {
    i64::try_from(seq).map_err(|_| CoreError::InvalidInput("sequence number too large".into()))
}
