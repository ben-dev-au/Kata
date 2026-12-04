# Sync format, version 1

How Kata keeps devices in step through a folder that a cloud provider syncs (iCloud Drive, Dropbox, any synced folder). Any program can read these files; only Kata should write them.

## Principles

- **Every file is written once and never changed.** New changes go in new files. A provider never has two versions of one file to reconcile.
- **Files appear whole.** Kata writes a hidden temporary file and then links it to its final name, which fails if the name is taken. Where the file system can't link, Kata creates the file in place, and readers skip it until it is whole.
- **Every file's length is known before it is read:** a segment's name says it, and an archive's cover says it. A file cut short, emptied, or still arriving shows in a folder listing, unread.
- **A file is used only when whole.** A file still arriving, cut short, or not what its name says is skipped and tried again on the next sync.
- **A damaged file never strands its events.** A file shorter than promised for 3 rounds in a row no longer counts as holding its events, so a device that holds them publishes them again (as an archive, when the segment's name is taken).
- **Nothing is deleted until it is proven covered** by another file that the deleting device wrote and read back.
- **The folder is untrusted.** Names are matched exactly, no file over 64 MB is read, and nothing in a file names a path.

## Layout

Everything lives in a `Kata` folder inside the folder the user picks.

| Path | What it holds |
|---|---|
| `format.json` | The format version: `{"format":1}`. Written by the first device. |
| `log/<writer>/<first>-<last>-<len>.jsonl` | A segment: events `first` to `last` of one writer, `len` bytes long. |
| `archive/<id>.jsonl` | An archive: events from many writers, in its cover's order. |
| `archive/<id>.cover.json` | The archive's cover: which events it holds. |
| `backups/<yyyy-mm-dd>.jsonl` | A daily export of the library, kept 30 days. |

**Names, exactly:**
- `<writer>` and `<id>` are lowercase hyphenated UUIDs (`0193a4f0-1c2d-7e3f-8a9b-0c1d2e3f4a5b`).
- `<first>`, `<last>` and `<len>` are decimal with no leading zeros. `first` is from 1, `last` is not below `first` and at most 9223372036854775807 (the largest sequence number stored), and `len` is at most 64 MB.
- A name promising more events than `len` bytes could hold (32 bytes an event, fewer than any takes) is not a segment.
- Anything else is not Kata's and is ignored, including the conflict copies providers make (`1-5-900 2.jsonl`) and download placeholders (`.1-5-900.jsonl.icloud`). Names starting with `.` are never read, and no name part is over 200 bytes.

## Files

Each file is JSON lines in UTF-8: one JSON value per line, and every line ends with a newline, the last one too. The first line is a header; the rest are events, one per line, exactly as `docs/data-model.md` describes them.

**Segment header:**
```json
{"kind":"segment","kata_sync":1,"writer":"<writer>","first":1,"last":5}
```
The header repeats the name. The file holds exactly the events `first` to `last` of `writer`, in order, each once.

**Archive header:**
```json
{"kind":"archive","kata_sync":1,"id":"<id>"}
```

**Cover** (one line, no events):
```json
{"kind":"cover","kata_sync":1,"id":"<id>","len":48213,"ranges":[{"writer":"<writer>","first":1,"last":250}]}
```
`len` is the archive's length in bytes. The archive holds exactly the events of each range, range by range in the cover's order. Ranges never overlap, and `len` must be able to hold them (32 bytes an event). An archive without its cover is ignored.

**A file is valid** only if all of these hold:
1. It is UTF-8 and ends with a newline.
2. Its header parses, with no unknown fields, and matches its name (segments) or its cover (archives).
3. It holds exactly the promised events, in order, each once.

Versions start at 1; a 0 is junk. A `format.json` above 1 comes from a newer Kata: this Kata stops syncing and changes nothing, and asks the user to update. A single file with `kata_sync` above 1 in a folder whose `format.json` says 1 is skipped like any other file this Kata can't use. A `format.json` that stays unreadable for 3 rounds is reported as damaged: deleting it lets a device write it again.

## Who writes and who deletes

- **Any device writes any segment the folder lacks,** not only its own events. Events never change and are named by writer and number, so a second copy of one is harmless.
- **"Lacks" counts only whole files.** A file shorter than promised still counts while it may be arriving, for 3 rounds; after that its events are published again. While an archive's cover can't be read yet (for up to 3 rounds), a device publishes nothing, since the archive may hold anything.
- **Compaction:** a device that has read and applied many segments writes one archive holding them, then its cover, reads both back, and only then deletes the segments. Covers are deleted before their archives.
- **Backups:** the first device to sync on a day writes that day's backup if none exists. Backups more than 30 days old by the device's own clock are deleted; a backup dated in the future is kept. A backup that can't be made is skipped; it never stops sync.
