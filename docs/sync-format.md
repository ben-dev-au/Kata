# Sync format, version 1

How Kata keeps devices in step through a folder that a cloud provider syncs (iCloud Drive, Dropbox, any synced folder). Any program can read these files; only Kata should write them.

## Principles

- **Every file is written once and never changed.** New changes go in new files. A provider never has two versions of one file to reconcile.
- **Files appear whole.** Kata writes a hidden temporary file and then links it to its final name, which fails if the name is taken. Where the file system can't link, Kata creates the file in place, and readers skip it until it is whole.
- **Every file's length is known before it is read:** a segment's name says it, and an archive's cover says it. A file cut short, emptied, or still arriving shows in a folder listing, unread.
- **A file is used only when whole.** A file still arriving, cut short, or not what its name says is skipped and tried again on the next sync.
- **A damaged file never strands its events while a device holding them syncs.** A device that can't use a file it needs (cut short, damaged, refused, or never downloading) asks for the file's events in `wanted/`, and a device holding them publishes them again as an archive. Only a device lacking the events can tell its copy is bad, so the device that sees the damage is the one that asks.
- **Nothing is deleted until it is proven covered** by another file that the deleting device wrote and read back.
- **The folder is untrusted.** Names are matched exactly (folders named by an id in any case), no file over 64 MB is read, and nothing in a file names a path.

## Layout

Everything lives in a `Kata` folder inside the folder the user picks.

| Path | What it holds |
|---|---|
| `format.json` | The format version: `{"format":1}`. Written by the first device. |
| `log/<writer>/<first>-<last>-<len>.jsonl` | A segment: events `first` to `last` of one writer, `len` bytes long. |
| `archive/<id>.jsonl` | An archive: events from many writers, in its cover's order. |
| `archive/<id>.cover.json` | The archive's cover: which events it holds. |
| `wanted/<requester>/<writer>-<first>-<last>-<attempt>-<asked>.json` | A request: the device `requester` can't use any file holding events `first` to `last` of `writer`. `attempt` counts from 0 and is at most 16; `asked` is when it asked. |
| `backups/<yyyy-mm-dd>.jsonl.gz` | A daily export of the library, gzip-compressed (`gunzip` opens it), for the 31 dates to appear most recently. |
| `backups/<yyyy-mm-dd> partial.jsonl.gz` | A day's export by a device that didn't yet hold every event the folder claimed (see Backups below). |

**Names, exactly:**
- `<writer>`, `<requester>` and `<id>` are hyphenated UUIDs (`0193a4f0-1c2d-7e3f-8a9b-0c1d2e3f4a5b`). Kata writes them in lowercase. A folder named in capitals still counts (some file systems change case), but a file name must be lowercase.
- `<first>`, `<last>`, `<len>`, `<attempt>` and `<asked>` are decimal with no leading zeros. `first` is from 1, `last` is not below `first` and at most 9223372036854775807 (the largest sequence number stored), and `len` is at most 64 MB. `asked` is milliseconds since 1970 by the asking device's clock, at most 9223372036854775807.
- A name promising more events than `len` bytes could hold (32 bytes an event, fewer than any takes) is not a segment.
- Anything else is not Kata's and is ignored, including the conflict copies providers make (`1-5-900 2.jsonl`) and download placeholders (`.1-5-900.jsonl.icloud`), which Kata on a Mac lists as their file, not downloaded yet, and removes with it. Kata can't start such a download itself: the provider or the person must. Nothing is written while `format.json` isn't downloaded, and after 20 rounds each round ends with an error saying so. Names starting with `.` are never read, and no name part is over 200 bytes.

## Files

Each file is JSON lines in UTF-8: one JSON value per line, and every line ends with a newline, the last one too. The first line is a header; the rest are events, one per line, exactly as `docs/data-model.md` describes them.

**Segment header:**
```json
{"kind":"segment","kata_sync":1,"writer":"<writer>","first":1,"last":5,"crc32":3735928559}
```
The header repeats the name. The file holds exactly the events `first` to `last` of `writer`, in order, each once. `crc32` is the CRC-32 (the one gzip and zip use) of every byte after the header's newline.

**Archive header:**
```json
{"kind":"archive","kata_sync":1,"id":"<id>","crc32":3735928559}
```
`crc32` as in a segment.

**Cover** (one line, no events):
```json
{"kind":"cover","kata_sync":1,"id":"<id>","len":48213,"ranges":[{"writer":"<writer>","first":1,"last":250}],"crc32":3735928559}
```
`crc32` is the CRC-32 of the JSON array `[id,len,ranges]`, written compactly with its fields in the order above (`["<id>",48213,[{"writer":"<writer>","first":1,"last":250}]]`). `len` is the archive's length in bytes. The archive holds exactly the events of each range, range by range in the cover's order. Ranges never overlap, and `len` must be able to hold them (32 bytes an event). An archive without its cover is ignored, as is a cover without its archive.

**Request** (one line; its name says everything, so readers never read it):
```json
{"kind":"wanted","kata_sync":1}
```

**A file is valid** only if all of these hold:
1. It is UTF-8 and ends with a newline.
2. Its header parses, with no unknown fields, and matches its name (segments) or its cover (archives).
3. Its `crc32` matches, so a change to any of its events (segments, archives) or to any field of a cover, its length the same, is refused. The header line itself is not covered: one changed there fails rule 2 or reads as a newer version.
4. It holds exactly the promised events, in order, each once.

Versions start at 1; a 0 is junk. Version 1 is not released yet, and until it is its names and file contents may still change: a request named the earlier way is not one, a file without a `crc32` is refused as damaged, and a backup written uncompressed (`backups/<yyyy-mm-dd>.jsonl`) is no longer counted or removed. Every device on a folder must run the same build until then. A `format.json` above 1 comes from a newer Kata: this Kata stops syncing and changes nothing, and asks the user to update. A single file with `kata_sync` above 1 in a folder whose `format.json` says 1 is skipped like any other file this Kata can't use. A `format.json` that stays unreadable for 3 rounds is reported as damaged: deleting it lets a device write it again.

## Who writes and who deletes

- **Any device writes any segment the folder lacks,** not only its own events. Events never change and are named by writer and number, so a second copy of one is harmless.
- **Every listed file counts as holding its events,** whole or not. Whether a copy is usable can differ from device to device, so the device that can't use one asks (below).
- **While an archive's cover can't be read yet,** a device publishes nothing, since the archive may hold anything: for up to 3 rounds when the cover is cut short or damaged, and up to 20 while it is still downloading. A cover from a newer Kata is passed over at once.
- **Requests:** a device that can't use a file it needs waits 3 rounds (20 while the file is still downloading, or listed but not found), then creates `wanted/<its id>/<writer>-<first>-<last>-0-<now>.json`, starting from the first event it lacks. Waits on a request are measured from its `asked` time, so they last across restarts. A time further ahead of a device's clock than the wait counts as passed, so a clock set wrong delays an answer by at most the wait again. An asking device whose clock is more than about 20 minutes off loses the writer's head start: every holder then answers at once, at a cost of one archive each. A clock before 1970 asks at 0.
- **Answers:** the events' writer answers at once; any other device holding them answers once 20 minutes have passed since the request was asked, time for the request to reach the writer, its answer to reach the asker, and the asker's removal of the request to reach everyone else, so one request usually costs one archive. An answer is an archive of the events asked for that the device holds (past any gap it has), one archive for each unbroken run of up to about 8 MB, for the requesting device alone. A request for many events is answered a part at a time, one part a round, each part the events numbered from one multiple of 10,000 to the next, and a device takes up no further request in a round once it has loaded 10,000 events (a part it could write nothing of doesn't count). Newer requests are taken up first. An answer's id is fixed by the requesting device and the events, not by who answers, so a request seen again, by a device after a restart or by another device holding the same events, is never answered twice. Only the archive starting at the first event asked for can complete a request, so only its id names the attempt, and not on the first attempt: a part sent before its asker asks for it again is the answer it would ask for. An archive already under an answer's name gets a cover only if it holds what the answer would. One cut short is taken as still arriving. One that doesn't hold what the answer would, or that hasn't downloaded after 20 rounds of asking for it, is passed over for the session, and that run is written under a second name, `stable_id("again <id>")`, which every device derives the same way; an answer standing under either name is the answer. If the second name is taken too, the device leaves that request until it is asked again or one of those names leaves the folder; after a restart both are judged again, with the rounds already waited still counted. A request counts as answered only while each of its answer's archives is listed with its cover; one that loses either is answered again. A device writes at most 4 answer archives a round, besides its compaction's one; asking for an archive that is downloading doesn't count, but at most 8 answers a round wait on downloads, and a request whose answer waits goes after the others until it is sent.
- **Asking again:** the asking device deletes its request once events for it arrive (and asks again from there if some are still missing), or once no file claims any of its events, which it knows only in a round when every folder could be listed and every cover read (a newer Kata's cover counts as read). Of a request listed under more than one name, only the newest attempt counts; the others are deleted. If none arrive (the answer couldn't be used, or never downloaded), it asks again as the next attempt 40 minutes after asking, then 80, doubling each time, up to attempt 16. A round writes at most 64 requests: those due to be asked again first, then new ones; the rest stay due and wait for the next round.
- **Compaction:** when the folder holds more than 256 segments, or more than 8 archives under 8 MB, a device packs the smallest of them whose events its library holds into one archive of up to about 16 MB, one archive a round. It writes the archive, then its cover, reads both back and checks they hold every event the files' names or covers claim, and only then deletes the files: segments, and covers before their archives. The archive's id comes from the events it holds, so devices compacting the same files at once write the same archive, and one already there under that id is read back like a new one and kept; one not downloaded yet is asked for and waited on for 20 rounds. One that doesn't hold those events, or never downloads, is passed over for an archive under a second name, as for answers; if both names are passed over, that compaction waits until one of those archives leaves the folder (after a restart both are judged again, as for answers). An archive or cover found cut short is taken as still arriving. A merge never deletes an archive under either of its own two names, so two devices that chose different names keep both. Where an archive and its second-named twin both stand, holding the same events (a compaction or an answer), a device that reads the first-named one back whole deletes the twin, one pair a round; an asker that can't read the first asks again. An archive read twice in a round counts one round of waiting. Archives holding events of any request still in `wanted/` aren't merged, as an answerer would only write the answers again. A compaction stopped at any point leaves every event in some file. Every round, compacting or not, a device deletes requests that have stood more than 30 days and more than twice their asker's wait before asking again: an asker gone for good, since an app opened again asks under a new id.
- **Waits add up across sessions:** the rounds a device has waited on a file are kept in its library, so a file that never downloads is given up on however short each session is. They are kept for the folder they were counted in, named as the system resolves it (links and a trailing `/` make no difference); a library syncs through one folder, so the counts of any other are dropped, and a folder moved or renamed starts counting afresh. Two programs syncing one library through different folders (an app and a command-line tool, say) drop each other's counts once a session each, so some waits start again; nothing more is lost.
- **Empty folders:** a device removes a `wanted/<id>/` or `log/<writer>/` folder it has seen empty for a day this session. Compaction empties writers' folders, and every session writes under a new writer, so without this they would pile up and slow every round. Unlike an archive's watch, a gap between rounds doesn't start the day again, so devices that sleep still clear them; but nothing is removed in the first round after a gap (or a clock jump), when the device's copy of the folder is at its most out of date. Not sooner: through a cloud provider, removing a folder may meet a request another device has just written into it, and the provider settles that its own way. A request lost so is asked again the next round its device still lacks the events; a segment lost so is published again by any device holding its events, since the folder then lacks them.
- **Archives left alone:** an archive without its cover is deleted once a device has watched it stand so for a day, syncing at least hourly all that time: a write or a removal that stopped between the two files. After a longer gap (a device asleep, or its clock jumping) the watch starts again, since the cover may still be on its way. A cover without its archive is kept: it claims nothing, and its archive, the big half, may only be listed late.
- **Backups:** the first device to sync on a day whose library holds every event the folder claims writes that day's backup, if none exists. A device still catching up leaves it to a later round or another device; but when neither that day nor the day before has a backup, it writes a partial one, `backups/<yyyy-mm-dd> partial.jsonl.gz`, so a folder that never catches up (a gone device's events lost) still gets one every other day, and a device holding everything still writes the day's full backup. The backups of the 31 dates to appear most recently are kept, and the rest deleted, copies (`2026-12-05 2.jsonl.gz`, or `2026-12-05.jsonl 2.gz` from a provider that adds its text before the last dot) and partial ones with their date. Each device keeps, with its library, the order in which it first saw each date (the earliest date first among those seen at once), and that order, never the date in a name, decides which are newest. So a device whose clock is set wrong only mislabels its own backups: the history keeps moving and is never emptied, though while a wrong clock runs there may be two backups a day. A device reports a clock that looks wrong (`clock_doubt`) when a backup is dated more than 2 days after its own today, or when one it hasn't seen before, past its first look at the folder, is dated more than 35 days before it: a backup written offline and uploaded weeks late stays inside that. A backup that can't be made is skipped; it never stops sync.
