# Kata data model

How Kata stores changes, and how devices that edit the same library end up with the same data.

## Events

Every change is an **event**. Each device keeps its own log of events and never edits an event once written. Other devices read the log and apply the events they haven't seen.

An event has three parts:

| Part | Meaning |
|---|---|
| `id` | Who made the change (see "Writer ids" below) and its sequence number. Each writer counts from 1 with no gaps. |
| `hlc` | A hybrid logical clock reading: wall time in milliseconds, a counter, and the device. It orders every change, even when device clocks disagree. |
| `op` | What changed. |

### Writer ids

The `device` in an event's `id` names a **writer**: one opening of the library on one device. Each time the library is opened it gets a new random id, which is never stored in the file.

**Why:** a library file can be copied: a backup restored, a Mac migrated, a file duplicated. If the id lived in the file, both copies would number their next change the same, and each would skip the other's as already held. A fresh id per opening rules that out without having to detect copies. The same approach is used by Yjs and Automerge.

**Cost:** each opening that writes adds one entry to the version vector. Ten thousand writers make it about 400 KB and finding new events about 26 ms, well within the sync budget.

### Kinds of change

| `op.type` | Meaning |
|---|---|
| `set_collection`, `set_deck`, `set_card` | Sets one or more fields. Creating something is a `set_*` with all its fields. |
| `delete` | Deletes a collection, deck or card. `batch`, the id of the first event of the delete it is part of, is the same on every event one delete writes; deletes from before it was added have none. |
| `review` | One answer to one prompt. Reviews are only ever added. |
| `retract` | Undoes one review, named by its event id. The review stays stored; no schedule counts it. |
| `setting` | Sets one setting that syncs: `name`, and `value` as JSON text (see "Settings"). |

A **prompt** is one thing a card asks. A basic card has one prompt (`front`). A reversed card has two (`front` and `back`). A cloze card has one per cloze number (`c1`, `c2` and so on). A picture card has one per number on its boxes, kept the same way; its picture and boxes are text in the front (see [Rendering](rendering.md#picture-cards)).

### Examples

Events are stored as JSON, one event per line. They are shown here spread over several lines.

Setting a card's fields:

```json
{
  "id": { "device": "6f1c2a3b-4d5e-4f60-8a7b-9c0d1e2f3a4b", "seq": 7 },
  "hlc": { "wall_ms": 1764800000000, "counter": 0, "device": "6f1c2a3b-4d5e-4f60-8a7b-9c0d1e2f3a4b" },
  "op": {
    "type": "set_card",
    "id": "01938a6e-1f2a-7b3c-8d4e-5f6a7b8c9d0e",
    "fields": [
      { "field": "deck", "value": "01938a6d-0000-7000-8000-000000000001" },
      { "field": "kind", "value": "cloze" },
      { "field": "front", "value": "fn {{c1::main}}()" },
      { "field": "tags", "value": ["rust"] }
    ]
  }
}
```

A review:

```json
{
  "id": { "device": "6f1c2a3b-4d5e-4f60-8a7b-9c0d1e2f3a4b", "seq": 8 },
  "hlc": { "wall_ms": 1764800000000, "counter": 0, "device": "6f1c2a3b-4d5e-4f60-8a7b-9c0d1e2f3a4b" },
  "op": {
    "type": "review",
    "prompt": { "card": "01938a6e-1f2a-7b3c-8d4e-5f6a7b8c9d0e", "key": "c1" },
    "grade": "good",
    "mode": "flip",
    "reviewed_at_ms": 1764800060000,
    "duration_ms": 4200
  }
}
```

Undoing that review:

```json
{
  "id": { "device": "6f1c2a3b-4d5e-4f60-8a7b-9c0d1e2f3a4b", "seq": 10 },
  "hlc": { "wall_ms": 1764800065000, "counter": 0, "device": "6f1c2a3b-4d5e-4f60-8a7b-9c0d1e2f3a4b" },
  "op": { "type": "retract", "review": { "device": "6f1c2a3b-4d5e-4f60-8a7b-9c0d1e2f3a4b", "seq": 8 } }
}
```

Deleting a deck:

```json
{
  "id": { "device": "6f1c2a3b-4d5e-4f60-8a7b-9c0d1e2f3a4b", "seq": 9 },
  "hlc": { "wall_ms": 1764800000000, "counter": 0, "device": "6f1c2a3b-4d5e-4f60-8a7b-9c0d1e2f3a4b" },
  "op": {
    "type": "delete",
    "target": { "kind": "deck", "id": "01938a6d-0000-7000-8000-000000000001" },
    "batch": { "device": "6f1c2a3b-4d5e-4f60-8a7b-9c0d1e2f3a4b", "seq": 7 }
  }
}
```

### Fields

| Entity | Fields |
|---|---|
| Collection | `name`, `archived` (its decks leave Home, Review and today's offer; their schedules carry on) |
| Deck | `name`, `collection` (or `null`), `code_language` (the language new code blocks in its cards start in, a short lower-case name such as `rust`; empty for none), `assessments` (its assessment dates, `YYYY-MM-DD`, sorted and each once; one value, so the later list wins whole), `nice` (every card in it is nice to learn), `parent` (the deck it sits inside, or `null` for the top; kept as written, see "Decks inside decks"), `archived` (it and everything inside it leave Home, Review and today's offer; their schedules carry on) |
| Card | `deck`, `kind` (`basic`, `reversed`, `cloze`, `typed`, `multiple_choice`, `picture`), `front`, `back`, `extra`, `tags`, `suspended`, `choices` (multiple-choice options), `nice` (nice to learn, not must-learn), `source` (where an imported card came from: `{"id": "anki:<guid>", "version": <the note's modified time>}`, `mochi:<id>` with its updated time, or `row:<16 hex digits of the file's name, lower-cased, hashed>:<32 hex digits of the row's cells, or a note's kind and text, hashed>` with version 0 for a row of text or a card from Markdown notes (SHA-256 both); the id at most 200 bytes; written when the card is first imported and whenever it takes the file's fields, never otherwise), `source_answers` (the latest answer time, the file's own, the card has taken from its source; see "Merging"), `added` (when the source made it, written once, when the card is first imported), `draft` (written by an assistant and waiting to be kept: `{"by": <the tool's name, at most 120 characters>, "source": <a document's title or path, at most 300, or null>, "passage": <the passage it came from, at most 4,000, or null>}`, or `null` once kept; a draft is never studied or counted, and Browse lists it only among drafts), `suggestion` (an assistant's change waiting beside the card, which is studied as it is meanwhile: `{"front", "back", "extra", "tags"}`, each `null` to leave that field as it is, and `"note"` as a draft's; `null` for none; at most 256 KB in all; keeping it writes its fields as an edit) |

A field made on a device holds at most 256 KB (`tags` and `choices` count whole), and one change at most 16 MB as an event, fields repeated and escaped, so every event fits a sync file; bigger ones are refused with `FieldTooLarge` or `ChangeTooLarge`, and one holding over a million JSON values (2^20: tags, choices and the like, empty ones included) with `TooManyValues`. This is a backstop: the editor and importers keep fields well under it. Events from other devices are refused only past the 16 MB and million-value limits, which no Kata writes; field sizes are taken as they are. The limits count the event as this device stores it, which can be a little longer than the line it came in (a uuid written without hyphens gains them), so every stored event fits an export line.

Grades are `again`, `hard`, `good` and `easy`. Study modes are `flip`, `typed`, `multiple_choice`, `match` and `cram`.

### Format version

The format version is **1**. Files that carry events record the version they were written with.

**Readers refuse what they don't understand.** An event with an unknown field, kind or value is an error, not something to skip. That way an older Kata never silently drops data written by a newer one.

## Export

An export holds a whole library as plain text, and a library can be rebuilt from it alone. Kata's daily backups use the same format, compressed with gzip.

- **JSON lines in UTF-8,** each line ending in a newline, the last one too.
- **The first line is a header:** `{"kata_export":1,"events":<count>}`.
- **Then every event,** one per line, exactly as described above, ordered by writer id and then sequence number.

**Importing** makes a new library file and refuses a path that exists. It builds the library under a hidden name beside the path (`.<name>.<id>.importing`) and puts it at the path only once whole. So nothing appears at the path when an import is stopped partway; a stopped import can leave the hidden file, which is safe to delete. It refuses the whole export, leaving nothing at the path, when:
- the export is cut short, or holds a line that isn't an event;
- the count differs from the header's, or an event appears twice;
- the header is from a newer Kata, or has a version no Kata writes (0).

The export format version is **1**, separate from the event format version.

## Settings

Settings that sync are kept by name in the `settings` table, each value JSON text, written by this device in one form (lists sorted, each item once), so setting a value already held writes nothing:

| Name | Value | Default |
|---|---|---|
| `daily_minutes` | 5, 10, 15, 20, 30, 45 or 60, or `null` | `null` (no limit) |
| `easy_days` | Weekdays, 1 Monday to 7 Sunday | `[]` |
| `holidays` | `[{ "from": "YYYY-MM-DD", "to": "YYYY-MM-DD" }]`, `from` not after `to` | `[]` |
| `new_per_day` | New cards a day with no daily time, 0 to 1,000 | 20 |
| `early_days` | Days before a holiday its due cards are offered early, 0 to 14 | 2 |
| `current_share` | Current topics' share of the daily time, in percent | 50 |
| `current_days` | Days a card counts as current once added, 1 to 365 | 14 |
| `near_days` | Days before an assessment its deck's cards come first, 0 to 60 | 5 |
| `final_days` | The last days before an assessment, kept for review (decision 96), 0 to 14 | 2 |
| `final_cards` | What those days offer besides what's due: `"likely_forget"` or `"every_card"` | `"likely_forget"` |
| `assistant_cards` | How cards from assistants (through MCP) arrive: `"drafts"` (kept by you before they're studied; an edit is a suggested change) or `"straight"` | `"drafts"` |
| `tool_cards` | How cards from other apps (through the AnkiConnect door) arrive: `"straight"` or `"drafts"` | `"straight"` |
| `rewinds` | The last 20 rewinds, oldest first: `[{ "point", "first_change", "at_ms" }]`, each clock as the hex of its stored key (see "Rewind") | `[]` |

A value this device can't hold is refused when set here. From another device, a name this Kata doesn't know is kept and ignored, and a known name's value that doesn't read counts as its default.

## Local tables

The `rendered` table holds each card's fields as HTML, with the renderer version that made them. It is **local to each device**:
- It is worked out from the card and the renderer, so it is never synced and never compared between devices.
- A device on a newer app may hold newer HTML for the same card. That is expected.
- A stored render from another renderer version is ignored on read (the card renders on the fly) and redone in idle batches.

More is worked out from the cards and their prompts, and kept as those change, by SQLite triggers or as each change is applied (so, like the rest of the projection, it is rebuilt from the events and never synced):
- **Each card's progress** (`cards.progress`): `new` until one of its prompts is reviewed, `mastered` once every prompt it asks has a stability of 21 days or more, `learning` between. Whether a card is due is not stored, as it changes with the clock: a list works it out on read, and shows a due card as due whatever its progress.
- **When each card was added** (`cards.added`): its `added` field if it has one (an imported card that brought answers), else the wall time of its first change, the smallest any of its changes carries, whatever order they arrive in. A change made later never moves it.
- **Where each card came from** (`cards.source`, `source_version`, `source_answers`), from its `source` and `source_answers` fields, indexed by source (deleted cards included) so importing a file again finds its cards. A card counts as edited since its import when any of `kind`, `front`, `back`, `extra`, `tags` or `choices` was set by a change later than its `source`.
- **Drafts and suggested changes** (`cards.draft`, `suggestion`, as JSON or `NULL`), indexed together (`cards_waiting`) for Browse's Drafts and their count. A deck's progress counts leave drafts out.
- **Each row's number for AnkiConnect tools** (`collections.api_id`, `decks.api_id`, `cards.api_id`): the first 8 bytes of the SHA-256 of its 16 id bytes, read big-endian, shifted right 11 bits (so JavaScript reads it exactly), plus 1. Worked out when the row is made, the same on every device, and indexed for lookup. Two rows may share one; a lookup gives both.
- **Each prompt's copies of its card** (`prompts.deck`, `studyable`, `nice`, `added`): its card's deck and added time, whether it can be studied (live, not suspended, not a draft, in a deck that isn't hidden), and whether it is nice to learn (its card's mark or its deck's), kept in step whenever the card or its deck's mark changes. Today's reads take each side's due prompts in due order from one covering index (`prompts_for_today`) and stop at a limit.
- **Where each deck sits** (`decks.tree_parent`, `tree_collection`, `path_key`, `hidden`), worked out from every deck's `parent`, `collection` and `archived` and each collection's `archived`, the same way on every device whatever order changes arrive in:
  - Its parent: the one written, unless that deck is gone, is itself, or would close a loop. A loop is cut at the deck whose `parent` was set last (by that field's clock, then by id), which sits at the top; its `parent` field keeps what was written.
  - Its collection: a deck at the top keeps its own; every other deck takes its top deck's.
  - Its place in tree order (`path_key`): its parent's key, then its name without case, then its id, so a deck comes before what is inside it and that before its next sibling. A key longer than 1 KB (about 40 levels of short names) is cut short and followed by how many levels below the cut its deck sits, so it still comes after every deck above it; decks that deep side by side share a key, and their ids order them.
  - Hidden: archived itself, inside a hidden deck, or at the top of an archived collection. A hidden deck's prompts can't be studied; their schedules don't change.
- **When things last changed and were studied** (`decks.edited`, `cards.edited`, `cards.studied`): the latest wall time of any change to the deck or card, and a card's latest answer not undone. A deck sorts by the latest of its own and its cards' (decision 120). The same whatever order changes arrive in.
- **Each prompt's first answer** (`reviews.first`): its earliest review not undone, by time then id, as folding orders them. How long new prompts take is read from these.
- **The search index** (`card_text`, an SQLite FTS5 table): the front, back and extra of every live card, cut into three-character pieces (case and accents ignored), so any part of a word, or of code, finds its card. Each word searched for must appear in one of a card's fields; FTS5's own syntax is never read from what the user types. A word under three characters (counted with accents removed) is looked for by scanning the cards, with case and accents ignored the same way. The index points at `cards` rows by rowid, which `VACUUM` keeps for that table.

The database schema version is **14** (separate from the event format version above, which stays at 1). Opening a version 1 file adds the empty `rendered` table; opening a version 1 or 2 file adds the empty `sync_counts` table, where sync keeps counts between sessions, each keyed by the folder it counts in (they are this device's alone: no events, never synced or exported). Opening a version 3 file or older works out every card's progress and fills the search index (measured on 35,000 cards: about 2 seconds, once). Opening a version 4 file adds the empty `retracted` table, the reviews undone (see "Merging"), which is projection like the rest. Opening a version 5 file gives every deck an empty `code_language`. Opening a version 6 file gives every deck no assessment dates, marks nothing nice to learn, and works out each card's added time from its stored changes. Opening a version 7 file puts every deck at the top of its collection, archives nothing, works out where each deck sits, and works out when each deck and card last changed (from the stored changes, passing over changes of only ignored fields as a live change does) and each card was last answered. Opening a version 8 file gives every deleted row no `delete_batch`, so its delete is told apart by device and time, and works out again the tree-order keys and when each deck last changed (a version 8 file may have counted a change of only ignored fields). Opening a version 9 file adds the empty source columns and their index. Opening a version 10 file adds the empty draft and suggestion columns and gives every row its number for AnkiConnect tools. Opening a version 11 file indexes the stored changes by clock and by what each is about (see "Rewind"). Opening a version 12 file adds the empty `media_unused_since` table: the day each stored file no card names was first seen unused here, and which were removed here and wait for sync to mark them in the folder (this device's alone, like `sync_counts`; see `docs/sync-format.md`). Opening a version 13 file adds the `strong_spans` table, each prompt's spans of being strong (stability at least 21 days) for mastered over time, and fills it from the stored answers (projection: every refold keeps it, and a rebuild clears and refills it).

## Images and text files

Images are files, not events. Each lives in `media/` beside the library file, named `<sha-256 of the bytes>.<ext>`: 64 lower-case hex digits and `png`, `jpg`, `gif` or `webp`. A card names one by that path (`![](media/<name>)`). Keeping a stored file (an image or a long field's text, new, kept again as when the same image is pasted twice, or fetched by sync) sets its modified time to the library clock's now where the system allows; for a day after that it is never listed as unused or removed, since a card still being written elsewhere may be about to name it (decision 156).

A field too long for a card (an imported one over 256 KB) is kept the same way as a text file, `<sha-256>.txt`: UTF-8, up to 20 MB, written by `Library::add_text`. The card keeps its opening and a link to it. A text file is never shown as an image (`is_image_name` says which names are) and is read only as plain text.

- **An image's type comes from the bytes** (their first few), never from a name; a text file is any UTF-8. A copy from another device is checked against its name by the kind the name says (`holds`), so text that happens to start as an image does is still text. PNG, JPEG, GIF, WebP and SVG are kept, up to 20 MB each.
- **An SVG can carry scripts, so it is written anew with only what draws** (`svg.rs`): named elements, attributes and styles, links to its own parts, and photos inside it. Anything else goes, animation too, and one that would draw more than a million elements is refused. This happens when it is added, and again each time it is shown, so a copy another device sent is never trusted and a stricter rule covers older pictures.
- **Written once, never changed.** The same bytes always give the same name, so adding an image twice writes nothing, and two devices can never disagree about a file.
- **Safe against a crash.** A file is written under a temporary name (`.<name>.<random>.tmp`), synced, then renamed, and the folder synced. Temporary files left by a crash are removed when the library opens.
- **Only exact names are paths.** `Library::media_path` answers only for a name matching the pattern above that exists, so `../library.kata` or an upper-case name is never a path.
- **Nothing deletes an image yet.** One no card uses stays until the cleanup on the data screen (Phase 11).
- A library in memory (tests, the web demo) keeps no images.

## Deleting

Two devices can disagree: one deletes a card while the other, not yet synced, edits it. Kata settles this with one rule.

**The later change wins.**
- Each collection, deck and card remembers the clock reading of its latest change and of its latest delete.
- It is **live** when it has never been deleted, or when its latest change is later than its latest delete.
- A review counts as a change to its card.
- Saving something without changing it is not a change. It writes nothing, so it can't bring back what another device deleted.

**Why:** an edit is never silently lost. The worst case is a deleted card coming back, which can simply be deleted again.

**Examples:**
- **Deleted on the Mac at 10:00, edited on the phone at 10:05.** After syncing, the card is back, with the edit.
- **Edited on the phone at 10:00, deleted on the Mac at 10:05.** After syncing, the card stays deleted.
- **A deck is deleted on the Mac. Before syncing, a card is added to it on the phone.** After syncing, the deck is back, holding just that card. A deck is live while any live card is in it.

**Deleting a deck deletes its cards,** one delete event per card, so each card follows the rule on its own.

**Deleting a deck with decks inside it** (`Library::delete_tree`) deletes every deck inside it and all their cards in one batch, and first says how many of each it takes (decision 117).

**Recently deleted** (decision 122) is worked out from the stored rows, so every device lists the same deletes once they have synced:
- One delete is every row whose latest delete carried the same `batch` (kept in `delete_batch`). A row deleted before deletes carried one is grouped by its `deleted` clock's device and wall time instead.
- Decks are followed up by their parents as written. Two devices can leave a loop that way; a deleted loop is listed once, under its smallest id.
- A deck taken with its deleted parent, or a card taken with its deleted deck, is listed under that bigger delete, not on its own.
- A delete is kept for 30 days (`KEPT_DAYS`). Restoring it is an ordinary change to each row it took (its name, or a card's suspended flag, written again), so the later-change rule brings them back.
- A deck whose collection is gone comes back in no collection; one whose parent is gone comes back at the top.

**Archiving** sets the deck's or collection's own `archived` flag (decision 118). Restoring clears only that flag: a deck archived on its own inside an archived collection stays archived. `Library::archived()` lists what was archived itself, with the decks and cards each holds.

**Collections only group decks.** Deleting a collection leaves its decks, which show as not in any collection, unless they are deleted with it: then one `batch` holds them all, and Recently deleted lists the collection alone.

## Rewind

Rewind (decision 71) puts the library back as it was at an earlier point by writing new changes, so every device ends the same and a rewind can itself be rewound. Nothing stored is removed.

**Points** are the hours with changes, newest first. Each is the clock reading of its hour's last change, so rewinding to it keeps that hour's changes whole.

**What is set back** comes from the changes after the point only:
- Each collection, deck and card they touched is worked out twice from its own changes: up to the point, and in all. Each field takes its latest change by clock, as merging does.
- What was live at the point gets every field that now differs set back to its value then (or its starting value, if unset then). Something deleted since comes back that way, as a change later than its delete.
- What wasn't live at the point and is now is deleted: cards first, then decks, then collections.
- Answers given after the point are undone. Answers from before it, undone since, are given again as new answers with the same prompt, grade, mode, time and duration, so they land where they were. A card the rewind deletes keeps its answers, so rewinding the rewind brings it back as it was.
- A setting changed since is set back by name to its value then, or its default.
- Import marks (`source`, `source_answers`) are kept, so importing a file again finds the cards it made. The one change: a card unedited since its import at the point takes its `source` from then again (with any text written back, or alone if it was edited and edited back), so it counts as unedited and importing again takes the file's newer fields. Importing it again also gives back the file's answers that a card holds only as undone (same prompt and time, every copy undone), so rewinding past an import and importing again brings its answers back. An answer undone by hand comes back the same way if it was one of that file's own. One exception: an answer the file dates later than the import began is stored at the import's start, so it no longer matches the file's time and doesn't come back. That needs a file whose clock ran ahead of this device's.

**Rewinds are kept** in the `rewinds` setting, which syncs and is never set back. Unlike other settings it is merged, not last write wins: each list that arrives is joined with the one stored, one record per `first_change`, keeping the latest 20, so rewinds two devices did before hearing of each other's can both be undone. Undoing one rewinds to just before its first change, on any device.

**Changes made elsewhere and synced later** (decision 92) come in on top, as any change does: a field the rewind didn't set keeps the other device's value, and that device's answers count.

The stored changes are indexed by clock (`events_by_clock`) and by what each is about (`events_by_target`: the entity's id, or `setting:` and the setting's name, read from the change), so finding points, previewing and rewinding read only the changes after the point and the touched things' own changes.

## Merging

Each device applies the events it gets from other devices. Every device that has the same events ends up with the same library, whatever order they arrived in.

**Fields: the latest change wins.**
- Each field (a card's front, a deck's name and so on) remembers the clock reading of the change that set it.
- A change is applied only if its clock reading is later. So two devices that edit the same field at once agree on one value: the later one.
- Two changes to the same thing never carry the same clock reading. Readings include the device, and a device's change to something is always later than that thing's latest reading.
- A device's clock can be wrong. A change to a card, deck or collection is always ordered after every change to it that the device already holds. So an edit or delete made after syncing is never lost to what was synced, even on a device whose clock is slow.
- To stop one badly wrong clock spreading, a device's own clock follows other devices' readings only up to an hour ahead of its wall clock. A change to something last changed by a device far ahead is still ordered just after that change, but the device's other changes keep their own time.

**Settings: the latest change wins, name by name,** as fields do: each name remembers the clock reading of the change that set it, and a change made after seeing another to the same name is ordered after it.

**Reviews are only added.** Every review from every device is kept. A prompt's schedule is worked out from all of its reviews, in the order they happened. A batch of events (a sync, an import, a rebuild) works out each prompt it touches once, after the batch, not once per answer.

**An imported card's answer mark only rises.** `source_answers` takes the largest value any change gives it, not the latest change, so a device importing a file after another's import has reached it can't lower the mark and bring an answer in again. Two devices that import the same file before either has synced the other's import both write its new answers, each as its own review, and after syncing those answers count twice (and new cards come in twice). So import a file on one device and let sync carry it to the others.

**Undoing a review always wins.** A `retract` adds its review to a set of undone reviews that only grows; a prompt's schedule leaves out every review in it. So devices agree whatever order a review and its undoing arrive in: one that arrives first is kept, and takes effect when its review comes. An undone review stays stored and can't be redone (a new answer is a new review; a rewind or an import that gives one back writes a new review with its prompt and time). Undoing changes no card, so it never brings back a deleted one. A prompt the card no longer asks, with every review of it undone, is left with no schedule, as if never asked.

**Getting an event twice changes nothing.** An event already stored is skipped. This includes a device's own events coming back to it.

**A batch of events is all or nothing.** If one event in it can't be read, none of the batch is kept, and it can be fetched again.

**Version vectors.** Each device keeps, for every writer it has heard from, the highest sequence number it holds with no gaps before it. Another device sends it only the events after that number. If an event goes missing in transit, the number stops before it, so it is sent again.

## Changes

- **Format version 1:** the first published version, with Kata's first release. Kinds of change and fields added since it was first written are in [sync-format.md](sync-format.md#files), under "Events newer Kata writes"; none changed the version.
