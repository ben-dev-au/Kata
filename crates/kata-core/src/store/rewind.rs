// SPDX-License-Identifier: AGPL-3.0-or-later
//! Rewind (decision 71): put the library back as it was at an earlier point
//! by writing new changes, so every device ends the same and the rewind
//! itself can be rewound.
//!
//! The changes after the point name what they touched. Each touched entity's
//! own changes are read through `events_by_target` and folded twice, up to
//! the point and in all, each field last write wins by clock as the core
//! does; the difference is written in one transaction. Answers given after
//! the point are undone, and answers from before it undone since are given
//! again (an undo can't itself be undone). Settings are compared by name.

use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::Library;
use super::apply::{DECK_IS_LIVE, SETTING_ENTITY, Table, target};
use super::codec::{HLC_KEY_LEN, hlc_from_key, hlc_key};
use super::media::named_media;
use crate::clock::Hlc;
use crate::error::{CoreError, Result};
use crate::event::{CardField, CollectionField, DeckField, EntityRef, Event, Op};
use crate::ids::{CardId, CollectionId, DeckId, DeviceId, EventId};
use crate::settings::{Setting, default_stored};

/// What a stored change is about, read from its body: an entity's id (a
/// change, a delete or an answer), or `setting:<name>`. The same text as
/// the index `events_by_target` is built on, so lookups use it.
pub(super) const TARGET: &str = "coalesce(json_extract(body, '$.op.id'), json_extract(body, '$.op.target.id'), \
     json_extract(body, '$.op.prompt.card'), 'setting:' || json_extract(body, '$.op.name'))";

/// The setting rewinds are recorded in. It syncs, and is never set back.
pub const REWINDS: &str = "rewinds";

/// The most rewinds kept in `rewinds`.
const KEPT_REWINDS: usize = 20;

const HOUR_MS: i64 = 3_600_000;

/// A point to rewind to: the end of an hour with changes.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct RewindPoint {
    /// The clock key of the hour's last change, in hex.
    pub key: String,
    /// The hour's start, for showing.
    pub hour_ms: i64,
}

/// What rewinding to a point would undo, counted from the changes after it.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct RewindPreview {
    /// Answers given since, which the rewind undoes.
    pub answers: u32,
    /// Answers given before the point and undone since, which it gives back.
    pub restored_answers: u32,
    /// Changes to collections, decks and cards there at the point.
    pub edits: u32,
    /// Collections, decks and cards made since.
    pub added: u32,
    pub deleted: u32,
    pub settings: u32,
    /// Stored files cards named at the point that are no longer here.
    pub missing_images: Vec<String>,
}

/// What a rewind wrote.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct RewindReport {
    /// Collections, decks, cards and settings set back.
    pub set: u32,
    pub deleted: u32,
    /// Answers given after the point, undone.
    pub undone: u32,
    /// Answers from before the point undone since, given again.
    pub restored_answers: u32,
}

/// A rewind done, kept so it can be undone, on any device.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct RewindRecord {
    /// The point rewound to, in hex.
    pub point: String,
    /// The clock key of the rewind's first change, in hex: undoing it
    /// rewinds to just before this.
    pub first_change: String,
    pub at_ms: i64,
}

/// Two rewind lists as one: every rewind either holds, by its first
/// change, then the latest [`KEPT_REWINDS`] by when they began. Merging in
/// any order gives the same list, so rewinds two devices did before hearing
/// of each other's can both be undone. `None` if either doesn't read (a
/// newer Kata's), for the caller to keep the later as it would any setting.
pub(super) fn merged_rewinds(stored: &str, incoming: &str) -> Option<String> {
    let stored: Vec<RewindRecord> = serde_json::from_str(stored).ok()?;
    let incoming: Vec<RewindRecord> = serde_json::from_str(incoming).ok()?;
    let mut all: BTreeMap<String, RewindRecord> = BTreeMap::new();
    for record in stored.into_iter().chain(incoming) {
        all.entry(record.first_change.clone()).or_insert(record);
    }
    // Keys in hex sort as the clock does: oldest first.
    let mut list: Vec<RewindRecord> = all.into_values().collect();
    if list.len() > KEPT_REWINDS {
        list.drain(..list.len() - KEPT_REWINDS);
    }
    serde_json::to_string(&list).ok()
}

/// A field of any entity.
#[derive(Clone, PartialEq, Debug)]
enum Field {
    Collection(CollectionField),
    Deck(DeckField),
    Card(CardField),
}

impl Field {
    fn name(&self) -> &'static str {
        match self {
            Self::Collection(f) => f.name(),
            Self::Deck(f) => f.name(),
            Self::Card(f) => f.name(),
        }
    }
}

/// An entity's state from its changes: each field's latest value, its
/// latest touch and its latest delete, by clock key.
#[derive(Default, Clone, Debug)]
struct State {
    fields: HashMap<&'static str, (Vec<u8>, Field)>,
    touch: Option<Vec<u8>>,
    deleted: Option<Vec<u8>>,
}

impl State {
    fn fold(&mut self, key: &[u8], op: &Op) {
        let fields: Vec<Field> = match op {
            Op::SetCollection { fields, .. } => fields.iter().cloned().map(Field::Collection).collect(),
            Op::SetDeck { fields, .. } => fields.iter().cloned().map(Field::Deck).collect(),
            Op::SetCard { fields, .. } => fields.iter().cloned().map(Field::Card).collect(),
            Op::Review(_) => Vec::new(),
            Op::Delete { .. } => {
                if self.deleted.as_deref().is_none_or(|d| key > d) {
                    self.deleted = Some(key.to_vec());
                }
                return;
            }
            Op::Retract { .. } | Op::Setting { .. } => return,
        };
        if self.touch.as_deref().is_none_or(|t| key > t) {
            self.touch = Some(key.to_vec());
        }
        for field in fields {
            let name = field.name();
            if self.fields.get(name).is_none_or(|(at, _)| key > at.as_slice()) {
                self.fields.insert(name, (key.to_vec(), field));
            }
        }
    }

    /// Live as the core decides it (`refresh_live`).
    fn live(&self, table: Table) -> bool {
        let own = match (&self.touch, &self.deleted) {
            (None, _) => false,
            (Some(_), None) => true,
            (Some(touch), Some(deleted)) => touch > deleted,
        };
        own && match table {
            Table::Cards => self.fields.contains_key("kind") && self.fields.contains_key("deck"),
            Table::Collections | Table::Decks => true,
        }
    }

    fn value(&self, name: &str) -> Option<&Field> {
        self.fields.get(name).map(|(_, field)| field)
    }

    /// A card's import mark, when no content field was set after it: not
    /// edited here since it last took the file's fields.
    fn unedited_source(&self) -> Option<&Field> {
        let (at, source) = self.fields.get("source")?;
        let edited = CONTENT.iter().any(|name| self.fields.get(name).is_some_and(|(key, _)| key > at));
        (!edited).then_some(source)
    }

    /// The newest content field set after a card's import mark: the edit
    /// that makes it count as edited since it last took the file's fields.
    fn edit_since_source(&self) -> Option<&Field> {
        let (at, _) = self.fields.get("source")?;
        CONTENT
            .iter()
            .filter_map(|name| self.fields.get(name))
            .filter(|(key, _)| key > at)
            .max_by(|(a, _), (b, _)| a.cmp(b))
            .map(|(_, field)| field)
    }
}

/// A card's content fields, as importing counts an edit (`CONTENT_FIELDS`).
const CONTENT: [&str; 6] = ["kind", "front", "back", "extra", "tags", "choices"];

/// A field's value before anything sets it. Fields with none (a card's
/// kind and deck, which every card has, and import marks, which only grow)
/// are left as they are.
fn default_of(table: Table, name: &str) -> Option<Field> {
    Some(match (table, name) {
        (Table::Collections, "name") => Field::Collection(CollectionField::Name(String::new())),
        (Table::Collections, "archived") => Field::Collection(CollectionField::Archived(false)),
        (Table::Decks, "name") => Field::Deck(DeckField::Name(String::new())),
        (Table::Decks, "collection") => Field::Deck(DeckField::Collection(None)),
        (Table::Decks, "code_language") => Field::Deck(DeckField::CodeLanguage(String::new())),
        (Table::Decks, "assessments") => Field::Deck(DeckField::Assessments(Vec::new())),
        (Table::Decks, "nice") => Field::Deck(DeckField::Nice(false)),
        (Table::Decks, "parent") => Field::Deck(DeckField::Parent(None)),
        (Table::Decks, "archived") => Field::Deck(DeckField::Archived(false)),
        (Table::Cards, "front") => Field::Card(CardField::Front(String::new())),
        (Table::Cards, "back") => Field::Card(CardField::Back(String::new())),
        (Table::Cards, "extra") => Field::Card(CardField::Extra(String::new())),
        (Table::Cards, "tags") => Field::Card(CardField::Tags(Vec::new())),
        (Table::Cards, "suspended") => Field::Card(CardField::Suspended(false)),
        (Table::Cards, "choices") => Field::Card(CardField::Choices(Vec::new())),
        (Table::Cards, "nice") => Field::Card(CardField::Nice(false)),
        (Table::Cards, "draft") => Field::Card(CardField::Draft(None)),
        (Table::Cards, "suggestion") => Field::Card(CardField::Suggestion(None)),
        _ => return None,
    })
}

/// The fields to write so an entity reads as it did at the point: each
/// that differs now, or, for one that isn't live now (`is` false), every
/// one, as something brought back has every field written.
fn fields_back(table: Table, past: &State, now: &State, is: bool) -> Vec<Field> {
    let mut names: Vec<&'static str> = past.fields.keys().chain(now.fields.keys()).copied().collect();
    names.sort_unstable();
    names.dedup();
    names
        .into_iter()
        .filter(|name| set_back(name))
        .filter_map(|name| {
            let want = past.value(name).cloned().or_else(|| default_of(table, name))?;
            (!is || now.value(name) != Some(&want)).then_some(want)
        })
        .collect()
}

/// Import marks only grow (`source_answers`) or can't be cleared
/// (`source`): a rewind leaves them, as importing again reads them.
fn set_back(name: &str) -> bool {
    !matches!(name, "source" | "source_answers")
}

fn set_op(table: Table, id: Uuid, fields: Vec<Field>) -> Op {
    match table {
        Table::Collections => Op::SetCollection {
            id: CollectionId::from_uuid(id),
            fields: fields
                .into_iter()
                .filter_map(|f| if let Field::Collection(f) = f { Some(f) } else { None })
                .collect(),
        },
        Table::Decks => Op::SetDeck {
            id: DeckId::from_uuid(id),
            fields: fields
                .into_iter()
                .filter_map(|f| if let Field::Deck(f) = f { Some(f) } else { None })
                .collect(),
        },
        Table::Cards => Op::SetCard {
            id: CardId::from_uuid(id),
            fields: fields
                .into_iter()
                .filter_map(|f| if let Field::Card(f) = f { Some(f) } else { None })
                .collect(),
        },
    }
}

fn entity(table: Table, id: Uuid) -> EntityRef {
    match table {
        Table::Collections => EntityRef::Collection(CollectionId::from_uuid(id)),
        Table::Decks => EntityRef::Deck(DeckId::from_uuid(id)),
        Table::Cards => EntityRef::Card(CardId::from_uuid(id)),
    }
}

/// Collections first, then decks, then cards: what holds before what is held.
fn rank(table: Table) -> u8 {
    match table {
        Table::Collections => 0,
        Table::Decks => 1,
        Table::Cards => 2,
    }
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

fn unhex(text: &str) -> Result<Vec<u8>> {
    let bad = || CoreError::InvalidInput(format!("not a rewind point: {text:?}"));
    if text.len() != HLC_KEY_LEN * 2 {
        return Err(bad());
    }
    (0..text.len())
        .step_by(2)
        .map(|i| text.get(i..i + 2).and_then(|pair| u8::from_str_radix(pair, 16).ok()).ok_or_else(bad))
        .collect()
}

/// The point's key, checked to be a clock key.
fn point_key(point: &str) -> Result<Vec<u8>> {
    let key = unhex(point)?;
    hlc_from_key(&key)?;
    Ok(key)
}

/// The smallest key in the hour starting `hour_ms`.
fn hour_start_key(hour_ms: i64) -> Vec<u8> {
    hlc_key(&Hlc { wall_ms: hour_ms, counter: 0, device: DeviceId::from_uuid(Uuid::nil()) })
}

/// What the changes after a point touched.
#[derive(Default)]
struct After {
    touched: BTreeMap<(u8, Uuid), Table>,
    answers: Vec<(EventId, Uuid)>,
    undone: Vec<EventId>,
    settings: HashSet<String>,
    deletes: u32,
}

/// The two states of a touched entity: at the point, and now.
struct Folded {
    past: State,
    now: State,
}

/// What a rewind writes, and what it means for the preview.
#[derive(Default)]
struct Plan {
    /// Fields set back.
    sets: Vec<Op>,
    /// What was made since, or changed while deleted, deleted.
    deletes: Vec<Op>,
    settings: Vec<Op>,
    /// Answers undone, then those given back.
    answers: Vec<Op>,
    undone: u32,
    restored: u32,
    /// There at the point and now, with a field to set back.
    edited: u32,
    /// There at the point, deleted since.
    brought_back: u32,
    /// Not there at the point and there now: the rewind deletes it.
    removed: u32,
    /// Stored files cards named at the point that are no longer here.
    missing: HashSet<String>,
}

/// A count of `n` things, as the page takes it.
fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

impl Library {
    /// Hours with changes, newest first, each as the point just after its
    /// last change: rewinding to one keeps its own hour whole.
    ///
    /// # Errors
    /// Database errors.
    pub fn rewind_points(&self) -> Result<Vec<RewindPoint>> {
        let mut before = self.conn.prepare_cached("SELECT max(hlc) FROM events WHERE hlc < ?1")?;
        let mut latest: Option<Vec<u8>> =
            self.conn.query_row("SELECT max(hlc) FROM events", [], |r| r.get(0))?;
        let mut points = Vec::new();
        while let Some(key) = latest {
            let hour_ms = hlc_from_key(&key)?.wall_ms.div_euclid(HOUR_MS) * HOUR_MS;
            points.push(RewindPoint { key: hex(&key), hour_ms });
            latest = before.query_row(params![hour_start_key(hour_ms)], |r| r.get(0))?;
        }
        Ok(points)
    }

    /// What rewinding to `point` would undo, from the changes after it and
    /// the touched entities' own changes only.
    ///
    /// # Errors
    /// `InvalidInput` for a point that isn't one; database or decoding errors.
    pub fn rewind_preview(&self, point: &str) -> Result<RewindPreview> {
        let key = point_key(point)?;
        // One revision throughout: sync writes through a connection of its own.
        let _snapshot = self.read_snapshot()?;
        let plan = self.plan(&key, &|_, _| {})?;
        let mut missing: Vec<String> = plan.missing.into_iter().collect();
        missing.sort_unstable();
        Ok(RewindPreview {
            answers: plan.undone,
            restored_answers: plan.restored,
            edits: plan.edited,
            added: plan.removed,
            deleted: plan.brought_back,
            settings: count(plan.settings.len()),
            missing_images: missing,
        })
    }

    /// Put the library back as it was at `point`, in one transaction:
    /// `progress(done, of)` as touched entities are worked out. The rewind
    /// is then recorded in `rewinds`, which is never set back.
    ///
    /// # Errors
    /// `InvalidInput` for a point that isn't one; database or decoding errors.
    pub fn rewind(&mut self, point: &str, progress: &dyn Fn(u32, u32)) -> Result<RewindReport> {
        let key = point_key(point)?;
        self.in_write(|lib| lib.rewind_within(point, &key, progress))
    }

    fn rewind_within(
        &mut self,
        point: &str,
        key: &[u8],
        progress: &dyn Fn(u32, u32),
    ) -> Result<RewindReport> {
        let plan = self.plan(key, progress)?;
        let report = RewindReport {
            set: count(plan.sets.len() + plan.settings.len()),
            deleted: count(plan.deletes.len()),
            undone: plan.undone,
            restored_answers: plan.restored,
        };
        let ops: Vec<Op> =
            plan.sets.into_iter().chain(plan.deletes).chain(plan.settings).chain(plan.answers).collect();
        let Some(first) = self.commit_whole(ops)?.first().map(|e| hlc_key(&e.hlc)) else {
            return Ok(report);
        };
        let mut kept = self.rewinds()?;
        kept.push(RewindRecord {
            point: point.to_owned(),
            first_change: hex(&first),
            at_ms: self.wall.now_ms(),
        });
        if kept.len() > KEPT_REWINDS {
            kept.drain(..kept.len() - KEPT_REWINDS);
        }
        let value = serde_json::to_string(&kept)?;
        self.commit_whole(vec![Op::Setting { name: REWINDS.into(), value }])?;
        Ok(report)
    }

    /// What rewinding to `key` writes, worked out without writing, so the
    /// preview says exactly what the rewind does: `progress(done, of)` as
    /// touched entities are worked out.
    fn plan(&self, key: &[u8], progress: &dyn Fn(u32, u32)) -> Result<Plan> {
        let after = self.after(key)?;
        let mut plan = Plan::default();
        let mut dying: HashSet<Uuid> = HashSet::new();
        let of = count(after.touched.len());
        for (done, (&(_, id), &table)) in after.touched.iter().enumerate() {
            if done % 256 == 0 {
                progress(count(done), of);
            }
            let Folded { past, now } = self.fold(table, id, key)?;
            let (was, is) = (past.live(table), now.live(table));
            if was {
                let mut fields = fields_back(table, &past, &now, is);
                if !is {
                    plan.brought_back += 1;
                }
                if matches!(table, Table::Cards) {
                    self.note_missing(&past, &mut plan.missing);
                }
                // Content written back is the rewind's, not an edit: a card
                // that hadn't been edited since its import at the point
                // takes its import mark again with it, so importing again
                // still takes the file's fields. So does one edited since
                // whose text is the same again: still an edit to importing.
                if let Some(source) = past.unedited_source()
                    && (fields.iter().any(|f| CONTENT.contains(&f.name()))
                        || (is && now.unedited_source().is_none()))
                {
                    fields.push(source.clone());
                } else if is
                    && now.unedited_source().is_some()
                    && !fields.iter().any(|f| CONTENT.contains(&f.name()))
                    && let Some(edit) = past.edit_since_source()
                {
                    // The other way (undoing such a rewind, say): edited at
                    // the point but not now, though its text is the same.
                    // Its newest edit is written again, so it counts as
                    // edited and importing again keeps its text.
                    fields.push(edit.clone());
                }
                // Counted with the mark: a card edited and edited back is
                // still a change the preview says it makes.
                if is && !fields.is_empty() {
                    plan.edited += 1;
                }
                if !fields.is_empty() {
                    plan.sets.push(set_op(table, id, fields));
                }
            } else {
                // Deleted at the point yet changed since (a deck a card
                // still showed, live now or deleted again): its fields go
                // back, then its delete, so what shows through the card is
                // as it was and the write never brings it back.
                let mut set = false;
                if past.touch.is_some() && !matches!(table, Table::Cards) {
                    let fields = fields_back(table, &past, &now, true);
                    if !fields.is_empty() {
                        plan.sets.push(set_op(table, id, fields));
                        set = true;
                    }
                }
                if is || set {
                    plan.deletes.push(Op::Delete { target: entity(table, id), batch: None });
                }
                if is {
                    plan.removed += 1;
                }
                if is && matches!(table, Table::Cards) {
                    dying.insert(id);
                }
            }
        }
        progress(of, of);
        let mut names: Vec<&String> = after.settings.iter().collect();
        names.sort_unstable();
        for name in names {
            if let Some(op) = self.setting_back(name, key)? {
                plan.settings.push(op);
            }
        }
        for (id, card) in &after.answers {
            if !dying.contains(card) && !self.is_retracted(*id)? {
                plan.answers.push(Op::Retract { review: *id });
                plan.undone += 1;
            }
        }
        // Each card's history read once, however many answers it gets back.
        let mut live_then: HashMap<Uuid, bool> = HashMap::new();
        for op in self.answers_from_before(&after.undone, key)? {
            // Only for a card live at the point: an answer touches its
            // card, so one given back would bring back a card deleted then
            // (and one this rewind deletes).
            if let Op::Review(review) = &op {
                let card = review.prompt.card.as_uuid();
                let live = if let Some(&live) = live_then.get(&card) {
                    live
                } else {
                    let live = self.fold(Table::Cards, card, key)?.past.live(Table::Cards);
                    live_then.insert(card, live);
                    live
                };
                if !live {
                    continue;
                }
            }
            plan.answers.push(op);
            plan.restored += 1;
        }
        Ok(plan)
    }

    /// Adds to `missing` each stored file the card `past` named that is no
    /// longer on this device.
    fn note_missing(&self, past: &State, missing: &mut HashSet<String>) {
        for name in ["front", "back", "extra", "choices"] {
            let text = match past.value(name) {
                Some(Field::Card(CardField::Front(t) | CardField::Back(t) | CardField::Extra(t))) => {
                    t.clone()
                }
                Some(Field::Card(CardField::Choices(items))) => items.join("\n"),
                _ => continue,
            };
            for media in named_media(&text) {
                if self.media_path(media).is_none() {
                    missing.insert(media.to_owned());
                }
            }
        }
    }

    /// Rewinds done, oldest first, as recorded on any device.
    ///
    /// # Errors
    /// Database errors.
    pub fn rewinds(&self) -> Result<Vec<RewindRecord>> {
        let stored: Option<String> = self
            .conn
            .prepare_cached("SELECT value FROM settings WHERE name = ?1")?
            .query_row(params![REWINDS], |r| r.get(0))
            .optional()?;
        // A list that doesn't read (a newer Kata's) is taken as none.
        Ok(stored.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default())
    }

    /// A mark in the stored changes, for [`Library::late_for_rewind`]:
    /// changes stored after it came after it.
    ///
    /// # Errors
    /// Database errors.
    pub fn change_mark(&self) -> Result<i64> {
        Ok(self.conn.query_row("SELECT coalesce(max(rowid), 0) FROM events", [], |r| r.get(0))?)
    }

    /// Decision 92: when changes stored since `mark` include one another
    /// device made before the latest rewind (an offline device's work, which
    /// comes in on top of it), that rewind's first change, in hex; else
    /// `None`. The rewinding device's own earlier changes were there when
    /// it rewound, so they don't count.
    ///
    /// # Errors
    /// Database errors, or a rewind record that isn't one.
    pub fn late_for_rewind(&self, mark: i64) -> Result<Option<String>> {
        let Some(latest) = self.rewinds()?.pop() else { return Ok(None) };
        let first = point_key(&latest.first_change)?;
        let point = point_key(&latest.point)?;
        let rewinder = hlc_from_key(&first)?.device;
        // Changes from before the point were meant to stay; of those between
        // it and the rewind, only one that still has its effect came late
        // (one the rewinder had, it undid).
        let bodies: Vec<String> = self
            .conn
            .prepare_cached(
                "SELECT body FROM events WHERE rowid > ?1 AND hlc > ?2 AND hlc < ?3 AND device != ?4",
            )?
            .query_map(params![mark, point, first, rewinder.as_uuid()], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for body in bodies {
            if self.still_counts(&serde_json::from_str(&body)?)? {
                return Ok(Some(latest.first_change));
            }
        }
        Ok(None)
    }

    /// Whether `event` still has its effect: an answer not undone, a field
    /// or setting it set still holding its value, a delete still standing.
    /// An answer or a field on something since deleted (as a rewind removes
    /// what was added after its point) has none. An undo of an answer counts
    /// as having none (rare, and the answer list shows it).
    fn still_counts(&self, event: &Event) -> Result<bool> {
        let key = hlc_key(&event.hlc);
        if !matches!(event.op, Op::Delete { .. })
            && let Some((table, id)) = target(&event.op)
        {
            let live = if matches!(table, Table::Decks) { DECK_IS_LIVE } else { "d.live = 1" };
            let sql = format!("SELECT 1 FROM {} d WHERE d.id = ?1 AND {live}", table.name());
            if self.conn.query_row(&sql, params![id.as_bytes()], |_| Ok(())).optional()?.is_none() {
                return Ok(false);
            }
        }
        let holds = |entity: &[u8], field: &str| -> Result<bool> {
            Ok(self
                .conn
                .prepare_cached("SELECT 1 FROM field_clocks WHERE entity = ?1 AND field = ?2 AND hlc = ?3")?
                .query_row(params![entity, field, key.as_slice()], |_| Ok(()))
                .optional()?
                .is_some())
        };
        let any_holds = |id: Uuid, names: &mut dyn Iterator<Item = &'static str>| -> Result<bool> {
            for name in names {
                if holds(id.as_bytes(), name)? {
                    return Ok(true);
                }
            }
            Ok(false)
        };
        match &event.op {
            Op::Review(_) => Ok(!self.is_retracted(event.id)?),
            Op::SetCollection { id, fields } => {
                any_holds(id.as_uuid(), &mut fields.iter().map(CollectionField::name))
            }
            Op::SetDeck { id, fields } => any_holds(id.as_uuid(), &mut fields.iter().map(DeckField::name)),
            Op::SetCard { id, fields } => any_holds(id.as_uuid(), &mut fields.iter().map(CardField::name)),
            Op::Setting { name, .. } => holds(SETTING_ENTITY, name),
            Op::Delete { .. } => {
                let Some((table, id)) = target(&event.op) else { return Ok(false) };
                let sql =
                    format!("SELECT 1 FROM {} WHERE id = ?1 AND live = 0 AND deleted = ?2", table.name());
                Ok(self
                    .conn
                    .query_row(&sql, params![id.as_bytes(), key.as_slice()], |_| Ok(()))
                    .optional()?
                    .is_some())
            }
            Op::Retract { .. } => Ok(false),
        }
    }

    /// The point that undoes `record`: just before its first change.
    ///
    /// # Errors
    /// `InvalidInput` for a record that isn't one; `NotFound` when nothing
    /// came before it; database errors.
    pub fn undo_point(&self, record: &RewindRecord) -> Result<String> {
        let first = point_key(&record.first_change)?;
        let before: Option<Vec<u8>> =
            self.conn
                .query_row("SELECT max(hlc) FROM events WHERE hlc < ?1", params![first], |r| r.get(0))?;
        before.map(|key| hex(&key)).ok_or_else(|| CoreError::NotFound("a point before the rewind".into()))
    }

    /// The changes after `key`: what they touched, and their answers,
    /// undos and settings.
    fn after(&self, key: &[u8]) -> Result<After> {
        let mut after = After::default();
        let mut stmt = self.conn.prepare_cached("SELECT body FROM events WHERE hlc > ?1")?;
        let mut rows = stmt.query(params![key])?;
        while let Some(row) = rows.next()? {
            let event: Event = serde_json::from_str(&row.get::<_, String>(0)?)?;
            if let Some((table, id)) = target(&event.op) {
                after.touched.insert((rank(table), id), table);
            }
            match event.op {
                Op::Review(review) => after.answers.push((event.id, review.prompt.card.as_uuid())),
                Op::Retract { review } => after.undone.push(review),
                Op::Setting { name, .. } if name != REWINDS => {
                    after.settings.insert(name);
                }
                Op::Delete { .. } => after.deletes += 1,
                Op::SetCollection { .. } | Op::SetDeck { .. } | Op::SetCard { .. } | Op::Setting { .. } => {}
            }
        }
        Ok(after)
    }

    /// The entity's own changes, folded up to `key` and in all.
    fn fold(&self, table: Table, id: Uuid, key: &[u8]) -> Result<Folded> {
        let sql = format!("SELECT hlc, body FROM events WHERE {TARGET} = ?1 ORDER BY hlc");
        let mut stmt = self.conn.prepare_cached(&sql)?;
        let mut rows = stmt.query(params![id.to_string()])?;
        let mut folded = Folded { past: State::default(), now: State::default() };
        while let Some(row) = rows.next()? {
            let at: Vec<u8> = row.get(0)?;
            let event: Event = serde_json::from_str(&row.get::<_, String>(1)?)?;
            // A uuid is one entity's; a change naming it as another kind
            // (never written by Kata) is passed over.
            if target(&event.op).is_none_or(|(t, _)| rank(t) != rank(table)) {
                continue;
            }
            folded.now.fold(&at, &event.op);
            if at.as_slice() <= key {
                folded.past.fold(&at, &event.op);
            }
        }
        Ok(folded)
    }

    /// The change that sets `name` back to its value at `key` (its default
    /// when it wasn't set then), if it differs now. A setting this Kata
    /// doesn't know, never set then, is left as it is.
    fn setting_back(&self, name: &str, key: &[u8]) -> Result<Option<Op>> {
        let sql =
            format!("SELECT body FROM events WHERE {TARGET} = ?1 AND hlc <= ?2 ORDER BY hlc DESC LIMIT 1");
        let then: Option<String> = self
            .conn
            .prepare_cached(&sql)?
            .query_row(params![format!("setting:{name}"), key], |r| r.get(0))
            .optional()?;
        let then = match then {
            Some(body) => match serde_json::from_str::<Event>(&body)?.op {
                Op::Setting { value, .. } => value,
                _ => return Ok(None),
            },
            None => match name.parse::<Setting>() {
                Ok(setting) => default_stored(setting)?,
                Err(_) => return Ok(None),
            },
        };
        let now: Option<String> = self
            .conn
            .prepare_cached("SELECT value FROM settings WHERE name = ?1")?
            .query_row(params![name], |r| r.get(0))
            .optional()?;
        Ok((now.as_deref() != Some(then.as_str()))
            .then(|| Op::Setting { name: name.to_owned(), value: then }))
    }

    fn is_retracted(&self, id: EventId) -> Result<bool> {
        Ok(self
            .conn
            .prepare_cached("SELECT 1 FROM retracted WHERE device = ?1 AND seq = ?2")?
            .query_row(params![id.device.as_uuid(), i64::try_from(id.seq).unwrap_or(i64::MAX)], |_| Ok(()))
            .optional()?
            .is_some())
    }

    /// The answers from before `key` undone after it, each given again once:
    /// the same prompt, grade, mode, time and duration, so it lands where
    /// the original was. One some device had already undone by `key` wasn't
    /// counted then, so stays undone.
    fn answers_from_before(&self, undone: &[EventId], key: &[u8]) -> Result<Vec<Op>> {
        let mut seen = HashSet::new();
        let mut found = Vec::new();
        for &review in undone {
            if seen.insert(review)
                && let Some((at, op)) = self.answer_before(review, key)?
            {
                found.push((review, at, op));
            }
        }
        let Some(earliest) = found.iter().map(|(_, at, _)| at.clone()).min() else { return Ok(Vec::new()) };
        let undone_by_then = self.undone_between(&earliest, key)?;
        Ok(found
            .into_iter()
            .filter(|(review, _, _)| !undone_by_then.contains(review))
            .map(|(_, _, op)| op)
            .collect())
    }

    /// The answer `review`, with its clock, if it was given at or before `key`.
    fn answer_before(&self, review: EventId, key: &[u8]) -> Result<Option<(Vec<u8>, Op)>> {
        let found: Option<(Vec<u8>, String)> = self
            .conn
            .prepare_cached("SELECT hlc, body FROM events WHERE device = ?1 AND seq = ?2")?
            .query_row(params![review.device.as_uuid(), i64::try_from(review.seq).unwrap_or(i64::MAX)], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?;
        let Some((at, body)) = found else { return Ok(None) };
        if at.as_slice() > key {
            return Ok(None);
        }
        Ok(match serde_json::from_str::<Event>(&body)?.op {
            op @ Op::Review(_) => Some((at, op)),
            _ => None,
        })
    }

    /// The answers undone by changes after `from`, up to and with `key`.
    fn undone_between(&self, from: &[u8], key: &[u8]) -> Result<HashSet<EventId>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT body FROM events WHERE hlc > ?1 AND hlc <= ?2 AND json_extract(body, '$.op.type') = 'retract'",
        )?;
        let mut rows = stmt.query(params![from, key])?;
        let mut undone = HashSet::new();
        while let Some(row) = rows.next()? {
            if let Op::Retract { review } = serde_json::from_str::<Event>(&row.get::<_, String>(0)?)?.op {
                undone.insert(review);
            }
        }
        Ok(undone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::clock::ManualClock;

    /// The rewind reads one thing's changes, and one setting's, through
    /// the index, never the whole log.
    #[test]
    fn a_things_own_changes_are_read_through_the_index() {
        let lib = Library::open_in_memory(Box::new(ManualClock::new(0))).unwrap();
        let plan: Vec<String> = lib
            .conn
            .prepare(&format!(
                "EXPLAIN QUERY PLAN SELECT hlc, body FROM events WHERE {TARGET} = 'x' ORDER BY hlc"
            ))
            .unwrap()
            .query_map([], |r| r.get::<_, String>(3))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert!(plan.iter().any(|step| step.contains("events_by_target")), "{plan:?}");
        assert!(!plan.iter().any(|step| step.contains("TEMP B-TREE")), "already in clock order: {plan:?}");
    }

    #[test]
    fn points_read_back_as_written() {
        let key = hour_start_key(1_800_000_000_000);
        assert_eq!(point_key(&hex(&key)).unwrap(), key);
        assert!(point_key("not hex").is_err());
        assert!(point_key(&"zz".repeat(HLC_KEY_LEN)).is_err());
    }
}
