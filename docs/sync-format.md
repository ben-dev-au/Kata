# Sync format, version 1

How Kata keeps devices in step through a folder that a cloud provider syncs (iCloud Drive, Dropbox, any synced folder). Any program can read these files; only Kata should write them.

## Principles

- **Every file is written once and never changed.** New changes go in new files. A provider never has two versions of one file to reconcile.
- **Files appear whole.** Kata writes a hidden temporary file and then links it to its final name, which fails if the name is taken. Where the file system can't link, Kata creates the file in place, and readers skip it until it is whole.
- **A file is used only when whole.** A file still arriving, cut short, or not what its name says is skipped and tried again on the next sync.
- **Nothing is deleted until it is proven covered** by another file that the deleting device wrote and read back.
- **The folder is untrusted.** Names are matched exactly, no file over 64 MB is read, and nothing in a file names a path.

## Layout

Everything lives in a `Kata` folder inside the folder the user picks.

| Path | What it holds |
|---|---|
| `format.json` | The format version: `{"format":1}`. Written by the first device. |
| `log/<writer>/<first>-<last>.jsonl` | A segment: events `first` to `last` of one writer. |
| `archive/<id>.jsonl` | An archive: events from many writers, in its cover's order. |
| `archive/<id>.cover.json` | The archive's cover: which events it holds. |
| `backups/<yyyy-mm-dd>.jsonl` | A daily export of the library, kept 30 days. |

**Names, exactly:**
- `<writer>` and `<id>` are lowercase hyphenated UUIDs (`0193a4f0-1c2d-7e3f-8a9b-0c1d2e3f4a5b`).
- `<first>` and `<last>` are decimal, from 1, with no leading zeros, and `last` is not below `first`.
- Anything else is not Kata's and is ignored, including the conflict copies providers make (`1-5 2.jsonl`) and download placeholders (`.1-5.jsonl.icloud`). Names starting with `.` are never read.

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
{"kind":"cover","kata_sync":1,"id":"<id>","ranges":[{"writer":"<writer>","first":1,"last":250}]}
```
The archive holds exactly the events of each range, range by range in the cover's order. Ranges never overlap. An archive without its cover is ignored.

**A file is valid** only if all of these hold:
1. It is UTF-8 and ends with a newline.
2. Its header parses, with no unknown fields, and matches its name (segments) or its cover (archives).
3. It holds exactly the promised events, in order, each once.

A header with `kata_sync` above 1, or a `format.json` above 1, comes from a newer Kata: this Kata stops syncing and changes nothing, and asks the user to update.

## Who writes and who deletes

- **Any device writes any segment the folder lacks,** not only its own events. Events never change and are named by writer and number, so a second copy of one is harmless.
- **Compaction:** a device that has read and applied many segments writes one archive holding them, then its cover, reads both back, and only then deletes the segments. Covers are deleted before their archives.
- **Backups:** the first device to sync on a day writes that day's backup if none exists. Backups more than 30 days old by the device's own clock are deleted; a backup dated in the future is kept.
