// SPDX-License-Identifier: AGPL-3.0-or-later
//! The collection: a SQLite file from an untrusted package, opened read-only
//! with its schema distrusted, checked whole before any row is read, and
//! read under limits on rows, text, value size and time.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use rusqlite::trace::{TraceEvent, TraceEventCodes};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags, Row, limits::Limit};

use crate::proto;
use crate::{
    ImportError, Limits, Note, NoteType, Package, SkippedNote, SourceCard, SourceKind, SourceReview,
    SourceState, Template,
};

/// The largest single value SQLite will hand back: a backstop behind the
/// field limit, which skips large notes before their text is read.
const MAX_VALUE: i32 = 64 << 20;

/// What a note's text costs, as SQL over the notes table.
/// A column left NULL counts as empty, so its note is still read or listed.
const NOTE_BYTES: &str =
    "(coalesce(octet_length(flds), 0) + coalesce(octet_length(tags), 0) + coalesce(octet_length(guid), 0))";
/// Modern collections (schema 18 on) keep note types and decks in tables.
const MODERN: i64 = 18;
const TABLES: [&str; 4] = ["col", "notes", "cards", "revlog"];
const MODERN_TABLES: [&str; 4] = ["notetypes", "fields", "templates", "decks"];
/// What newer Anki writes into the legacy stand-in it puts beside a modern collection.
const UPDATE_NOTE: &str = "please update to the latest anki";

pub(super) fn read(path: &Path, limits: &Limits) -> Result<Package, ImportError> {
    let c = open(path, limits, Instant::now)?;
    tables_are_tables(&c, &TABLES)?;
    let (ver, models, decks): (i64, String, String) =
        c.query_row("SELECT ver, models, decks FROM col", [], |r| {
            Ok((int(r, 0)?, text(r, 1)?, text(r, 2)?))
        })?;
    let modern = ver >= MODERN;
    if modern {
        tables_are_tables(&c, &MODERN_TABLES)?;
    }

    count(&c, "notes", u64::from(limits.notes), "too many notes")?;
    count(&c, "cards", u64::from(limits.cards), "too many cards")?;
    count(&c, "revlog", u64::from(limits.reviews), "too many answers")?;

    // A note's text is its fields, its tags and its id, all read in full.
    let skipped = rows(
        &c,
        &format!("SELECT id, {NOTE_BYTES} FROM notes WHERE {NOTE_BYTES} > ?1 ORDER BY id"),
        limits.field_bytes,
        |r| Ok(SkippedNote { id: int(r, 0)?, bytes: u64::try_from(int(r, 1)?).unwrap_or(0) }),
    )?;
    let text_bytes: i64 = c.query_row(
        &format!("SELECT coalesce(sum({NOTE_BYTES}), 0) FROM notes WHERE {NOTE_BYTES} <= ?1"),
        [i64::try_from(limits.field_bytes).unwrap_or(i64::MAX)],
        |r| r.get(0),
    )?;
    if u64::try_from(text_bytes).unwrap_or(0) > limits.text_bytes {
        return Err(ImportError::TooLarge { what: "too much note text" });
    }
    let notes = rows(
        &c,
        &format!("SELECT id, guid, mid, mod, tags, flds FROM notes WHERE {NOTE_BYTES} <= ?1 ORDER BY id"),
        limits.field_bytes,
        |r| {
            Ok(Note {
                id: int(r, 0)?,
                guid: text(r, 1)?,
                mid: int(r, 2)?,
                modified_s: int(r, 3)?,
                tags: text(r, 4)?.split_whitespace().map(str::to_string).collect(),
                fields: text(r, 5)?.split('\x1f').map(str::to_string).collect(),
            })
        },
    )?;
    if !modern && is_update_stand_in(&notes) {
        return Err(ImportError::Unsupported(
            "This file holds only a note asking for a newer version of Anki. Update Anki, export it again and import that file.".into(),
        ));
    }
    // A card in a filtered deck (a custom study session) belongs to its
    // home deck, `odid`; packages without the column hold none.
    let has_home: bool = c.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('cards') WHERE name = 'odid')",
        [],
        |r| r.get(0),
    )?;
    let deck = if has_home { "CASE WHEN odid != 0 THEN odid ELSE did END" } else { "did" };
    let query = format!("SELECT id, nid, {deck}, ord, type, queue FROM cards WHERE ?1 ORDER BY id");
    let cards = rows(&c, &query, 1, |r| {
        Ok(SourceCard {
            id: int(r, 0)?,
            note: int(r, 1)?,
            deck: int(r, 2)?,
            ord: u32::try_from(int(r, 3)?).unwrap_or(0),
            state: match int(r, 4)? {
                1 => SourceState::Learning,
                2 => SourceState::Review,
                3 => SourceState::Relearning,
                _ => SourceState::New,
            },
            suspended: int(r, 5)? == -1,
        })
    })?;
    let reviews = rows(
        &c,
        "SELECT id, cid, ease, time, type FROM revlog WHERE ease BETWEEN 1 AND 4 AND ?1 ORDER BY id",
        1,
        |r| {
            Ok(SourceReview {
                card: int(r, 1)?,
                at_ms: int(r, 0)?,
                grade: u8::try_from(int(r, 2)?).unwrap_or(0),
                duration_ms: u32::try_from(int(r, 3)?.max(0)).unwrap_or(u32::MAX),
                kind: u8::try_from(int(r, 4)?).unwrap_or(u8::MAX),
            })
        },
    )?;
    let (types, decks) = if modern {
        (modern_types(&c)?, modern_decks(&c)?)
    } else {
        (legacy_types(&models)?, legacy_decks(&decks)?)
    };
    Ok(Package {
        source: SourceKind::Anki,
        name: String::new(),
        decks,
        types,
        notes,
        cards,
        reviews,
        media: BTreeMap::new(),
        skipped,
    })
}

/// Newer Anki's stand-in: a legacy collection of one note whose only
/// text is its request to update. A deck that merely quotes it is cards.
fn is_update_stand_in(notes: &[Note]) -> bool {
    let [note] = notes else { return false };
    let mut fields = note.fields.iter();
    fields.next().is_some_and(|f| f.trim().to_lowercase().starts_with(UPDATE_NOTE))
        && fields.all(|f| f.trim().is_empty())
}

/// How many of SQLite's steps run between looks at the clock.
const PROGRESS_STEPS: i32 = 10_000;

fn open(path: &Path, limits: &Limits, now: fn() -> Instant) -> Result<Connection, ImportError> {
    let mut c = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    c.set_limit(Limit::SQLITE_LIMIT_LENGTH, MAX_VALUE)?;
    // Anki's newer tables sort names in its own case-blind order; reading needs it registered, not exact.
    c.create_collation("unicase", |a: &str, b: &str| a.to_lowercase().cmp(&b.to_lowercase()))?;
    // Each statement may run for the limit, timed from when it starts.
    let most = Duration::from_secs(u64::from(limits.seconds));
    let started = Arc::new(Mutex::new(now()));
    let restart = Arc::clone(&started);
    c.trace_v2(
        TraceEventCodes::SQLITE_TRACE_STMT,
        Some(move |_: TraceEvent<'_>| *restart.lock().unwrap_or_else(PoisonError::into_inner) = now()),
    )?;
    c.progress_handler(
        PROGRESS_STEPS,
        Some(move || now().duration_since(*started.lock().unwrap_or_else(PoisonError::into_inner)) > most),
    )?;
    c.execute_batch("PRAGMA trusted_schema = OFF; PRAGMA cell_size_check = ON; PRAGMA mmap_size = 0;")?;
    let check: String = c.query_row("PRAGMA quick_check(1)", [], |r| text(r, 0))?;
    if check != "ok" {
        return Err(ImportError::Damaged(check));
    }
    Ok(c)
}

/// Each name must be a table: a view in its place could run anything.
fn tables_are_tables(c: &Connection, names: &[&str]) -> Result<(), ImportError> {
    let kinds: HashMap<String, String> =
        rows(c, "SELECT name, type FROM sqlite_master WHERE ?1", 1, |r| Ok((text(r, 0)?, text(r, 1)?)))?
            .into_iter()
            .collect();
    for name in names {
        if kinds.get(*name).map(String::as_str) != Some("table") {
            return Err(ImportError::Damaged(format!("{name} isn't a table")));
        }
    }
    Ok(())
}

fn count(c: &Connection, table: &str, most: u64, what: &'static str) -> Result<(), ImportError> {
    let n: i64 = c.query_row(&format!("SELECT count() FROM {table}"), [], |r| r.get(0))?;
    if u64::try_from(n).unwrap_or(0) > most {
        return Err(ImportError::TooLarge { what });
    }
    Ok(())
}

fn rows<T>(
    c: &Connection,
    query: &str,
    param: u64,
    each: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>, ImportError> {
    let mut statement = c.prepare(query)?;
    let param = i64::try_from(param).unwrap_or(i64::MAX);
    Ok(statement.query_map([param], each)?.collect::<rusqlite::Result<Vec<T>>>()?)
}

fn modern_types(c: &Connection) -> Result<BTreeMap<i64, NoteType>, ImportError> {
    let damaged = |_| ImportError::Damaged("a note type's settings".into());
    let mut types = BTreeMap::new();
    for (id, name, config) in rows(c, "SELECT id, name, config FROM notetypes WHERE ?1", 1, |r| {
        Ok((int(r, 0)?, text(r, 1)?, bytes(r, 2)?))
    })? {
        let css = proto::text(&config, 3).map_err(damaged)?;
        let cloze = proto::number(&config, 1).map_err(damaged)? == 1;
        types.insert(id, NoteType { name, fields: Vec::new(), templates: Vec::new(), css, cloze });
    }
    for (id, name) in rows(c, "SELECT ntid, name FROM fields WHERE ?1 ORDER BY ntid, ord", 1, |r| {
        Ok((int(r, 0)?, text(r, 1)?))
    })? {
        if let Some(t) = types.get_mut(&id) {
            t.fields.push(name);
        }
    }
    for (id, name, config) in
        rows(c, "SELECT ntid, name, config FROM templates WHERE ?1 ORDER BY ntid, ord", 1, |r| {
            Ok((int(r, 0)?, text(r, 1)?, bytes(r, 2)?))
        })?
    {
        let front = proto::text(&config, 1).map_err(damaged)?;
        let back = proto::text(&config, 2).map_err(damaged)?;
        if let Some(t) = types.get_mut(&id) {
            t.templates.push(Template { name, front, back });
        }
    }
    Ok(types)
}

fn modern_decks(c: &Connection) -> Result<BTreeMap<i64, Vec<String>>, ImportError> {
    Ok(rows(c, "SELECT id, name FROM decks WHERE ?1", 1, |r| Ok((int(r, 0)?, path(&text(r, 1)?, "\x1f"))))?
        .into_iter()
        .collect())
}

/// A deck's path from its full name; one nested deeper than the library
/// allows sits at the deepest level, under its top ancestors.
fn path(name: &str, separator: &str) -> Vec<String> {
    let mut levels: Vec<&str> = name.split(separator).collect();
    if levels.len() > kata_core::MAX_DECK_LEVELS {
        let own = levels[levels.len() - 1];
        levels.truncate(kata_core::MAX_DECK_LEVELS - 1);
        levels.push(own);
    }
    levels.into_iter().map(str::to_string).collect()
}

type Object = serde_json::Map<String, serde_json::Value>;

/// A JSON object from the legacy `col` row, keyed by id.
fn json_objects(raw: &str, what: &str) -> Result<Vec<(i64, Object)>, ImportError> {
    let all: Object = serde_json::from_str(if raw.trim().is_empty() { "{}" } else { raw })
        .map_err(|e| ImportError::Damaged(format!("{what}: {e}")))?;
    Ok(all
        .into_iter()
        .filter_map(|(key, value)| {
            let serde_json::Value::Object(object) = value else { return None };
            let id = object.get("id").and_then(json_int).or_else(|| key.parse().ok())?;
            Some((id, object))
        })
        .collect())
}

fn json_int(v: &serde_json::Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_str()?.parse().ok())
}

fn json_text(object: &Object, key: &str) -> String {
    object.get(key).and_then(serde_json::Value::as_str).unwrap_or_default().to_string()
}

/// A list of objects, in the order of their `ord`.
fn by_ord(object: &Object, key: &str) -> Vec<Object> {
    let mut items: Vec<(i64, Object)> =
        object.get(key).and_then(serde_json::Value::as_array).map_or_else(Vec::new, |list| {
            list.iter()
                .filter_map(|v| v.as_object().cloned())
                .map(|o| (o.get("ord").and_then(json_int).unwrap_or(0), o))
                .collect()
        });
    items.sort_by_key(|(ord, _)| *ord);
    items.into_iter().map(|(_, o)| o).collect()
}

fn legacy_types(models: &str) -> Result<BTreeMap<i64, NoteType>, ImportError> {
    Ok(json_objects(models, "the note types")?
        .into_iter()
        .map(|(id, m)| {
            let t = NoteType {
                name: json_text(&m, "name"),
                fields: by_ord(&m, "flds").iter().map(|f| json_text(f, "name")).collect(),
                templates: by_ord(&m, "tmpls")
                    .iter()
                    .map(|t| Template {
                        name: json_text(t, "name"),
                        front: json_text(t, "qfmt"),
                        back: json_text(t, "afmt"),
                    })
                    .collect(),
                css: json_text(&m, "css"),
                cloze: m.get("type").and_then(json_int) == Some(1),
            };
            (id, t)
        })
        .collect())
}

fn legacy_decks(decks: &str) -> Result<BTreeMap<i64, Vec<String>>, ImportError> {
    Ok(json_objects(decks, "the decks")?
        .into_iter()
        .map(|(id, d)| (id, path(&json_text(&d, "name"), "::")))
        .collect())
}

/// Text from any kind of value: a hostile file may store anything anywhere.
fn text(r: &Row<'_>, i: usize) -> rusqlite::Result<String> {
    Ok(match r.get_ref(i)? {
        ValueRef::Null => String::new(),
        ValueRef::Integer(n) => n.to_string(),
        ValueRef::Real(f) => f.to_string(),
        ValueRef::Text(b) | ValueRef::Blob(b) => String::from_utf8_lossy(b).into_owned(),
    })
}

fn bytes(r: &Row<'_>, i: usize) -> rusqlite::Result<Vec<u8>> {
    Ok(match r.get_ref(i)? {
        ValueRef::Text(b) | ValueRef::Blob(b) => b.to_vec(),
        _ => Vec::new(),
    })
}

fn int(r: &Row<'_>, i: usize) -> rusqlite::Result<i64> {
    Ok(match r.get_ref(i)? {
        ValueRef::Integer(n) => n,
        ValueRef::Text(b) => std::str::from_utf8(b).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0),
        _ => 0,
    })
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    thread_local! {
        static EPOCH: Instant = Instant::now();
        static SECONDS: Cell<u64> = const { Cell::new(0) };
    }

    /// A clock that moves on a second each time it is read.
    fn ticking() -> Instant {
        let seconds = SECONDS.with(|s| {
            s.set(s.get() + 1);
            s.get()
        });
        EPOCH.with(|e| *e + Duration::from_secs(seconds))
    }

    const LONG: &str = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 200000) SELECT count() FROM n";

    #[test]
    fn each_statement_has_the_whole_time_limit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("c.sqlite");
        Connection::open(&path).unwrap().execute_batch("CREATE TABLE t (x)").unwrap();
        // How many times SQLite looks at the clock while running LONG once.
        let looks = Arc::new(AtomicU32::new(0));
        let mut plain = Connection::open(&path).unwrap();
        let counted = Arc::clone(&looks);
        plain
            .progress_handler(
                PROGRESS_STEPS,
                Some(move || {
                    counted.fetch_add(1, Ordering::Relaxed);
                    false
                }),
            )
            .unwrap();
        plain.query_row(LONG, [], |r| r.get::<_, i64>(0)).unwrap();
        let looks = looks.load(Ordering::Relaxed);
        assert!(looks > 2, "{looks}");
        // One run of LONG takes the whole limit on the ticking clock; each
        // run after it still has all of its own.
        let limits = Limits { seconds: looks, ..Limits::DEFAULT };
        let c = open(&path, &limits, ticking).unwrap();
        for _ in 0..3 {
            let n: i64 = c.query_row(LONG, [], |r| r.get(0)).unwrap();
            assert_eq!(n, 200_000);
        }
        // With a second less, one run alone is stopped.
        let limits = Limits { seconds: looks - 1, ..Limits::DEFAULT };
        let c = open(&path, &limits, ticking).unwrap();
        let err = ImportError::from(c.query_row(LONG, [], |r| r.get::<_, i64>(0)).unwrap_err());
        assert!(matches!(err, ImportError::TooLarge { what: "too slow to read" }), "{err:?}");
    }
}
