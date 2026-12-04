# Kata data model

How Kata stores changes, and how devices that edit the same library end up with the same data.

## Events

Every change is an **event**. Each device keeps its own log of events and never edits an event once written. Other devices read the log and apply the events they haven't seen.

An event has three parts:

| Part | Meaning |
|---|---|
| `id` | The device that made the change and its sequence number. Each device counts from 1 with no gaps. |
| `hlc` | A hybrid logical clock reading: wall time in milliseconds, a counter, and the device. It orders every change, even when device clocks disagree. |
| `op` | What changed. |

### Kinds of change

| `op.type` | Meaning |
|---|---|
| `set_collection`, `set_deck`, `set_card` | Sets one or more fields. Creating something is a `set_*` with all its fields. |
| `delete` | Deletes a collection, deck or card. |
| `review` | One answer to one prompt. Reviews are only ever added. |

A **prompt** is one thing a card asks. A basic card has one prompt (`front`). A reversed card has two (`front` and `back`). A cloze card has one per cloze number (`c1`, `c2` and so on).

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

Deleting a deck:

```json
{
  "id": { "device": "6f1c2a3b-4d5e-4f60-8a7b-9c0d1e2f3a4b", "seq": 9 },
  "hlc": { "wall_ms": 1764800000000, "counter": 0, "device": "6f1c2a3b-4d5e-4f60-8a7b-9c0d1e2f3a4b" },
  "op": { "type": "delete", "target": { "kind": "deck", "id": "01938a6d-0000-7000-8000-000000000001" } }
}
```

### Fields

| Entity | Fields |
|---|---|
| Collection | `name` |
| Deck | `name`, `collection` (or `null`) |
| Card | `deck`, `kind` (`basic`, `reversed`, `cloze`, `typed`, `multiple_choice`), `front`, `back`, `extra`, `tags`, `suspended`, `choices` (multiple-choice options) |

Grades are `again`, `hard`, `good` and `easy`. Study modes are `flip`, `typed`, `multiple_choice`, `match` and `cram`.

### Format version

The format version is **1**. Files that carry events record the version they were written with.

**Readers refuse what they don't understand.** An event with an unknown field, kind or value is an error, not something to skip. That way an older Kata never silently drops data written by a newer one.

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

**Collections only group decks.** Deleting a collection never deletes its decks; they show as not in any collection.

## Merging

Each device applies the events it gets from other devices. Every device that has the same events ends up with the same library, whatever order they arrived in.

**Fields: the latest change wins.**
- Each field (a card's front, a deck's name and so on) remembers the clock reading of the change that set it.
- A change is applied only if its clock reading is later. So two devices that edit the same field at once agree on one value: the later one.
- Two changes to the same thing never carry the same clock reading. Readings include the device, and a device's change to something is always later than that thing's latest reading.
- A device's clock can be wrong. A change to a card, deck or collection is always ordered after every change to it that the device already holds. So an edit or delete made after syncing is never lost to what was synced, even on a device whose clock is slow.
- To stop one badly wrong clock spreading, a device's own clock follows other devices' readings only up to an hour ahead of its wall clock. A change to something last changed by a device far ahead is still ordered just after that change, but the device's other changes keep their own time.

**Reviews are only added.** Every review from every device is kept. A prompt's schedule is worked out from all of its reviews, in the order they happened.

**Getting an event twice changes nothing.** An event already stored is skipped. This includes a device's own events coming back to it.

**A batch of events is all or nothing.** If one event in it can't be read, none of the batch is kept, and it can be fetched again.

**Version vectors.** Each device keeps, for every device it has heard from, the highest sequence number it holds with no gaps before it. Another device sends it only the events after that number. If an event goes missing in transit, the number stops before it, so it is sent again.
