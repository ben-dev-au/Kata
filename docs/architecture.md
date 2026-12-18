# Kata core architecture

How the `kata-core` crate is put together, how `kata-sync` uses it, and how the app (`kata-app` and `app/`) sits on top. For the stored format and the merge rules, see [data-model.md](data-model.md). For how card text becomes HTML (the `kata-render` crate), see [rendering.md](rendering.md).

## Layers

Each layer uses only the ones above it.

| Layer | Files | What it does |
|---|---|---|
| Ids and clocks | `ids.rs`, `clock.rs`, `version_vector.rs` | Ids for devices, collections, decks and cards. Hybrid logical clocks. Which events a device has seen. |
| Events | `event.rs`, `model.rs` | Every kind of change, and its JSON form. |
| Rules | `prompts.rs`, `scheduler.rs` | Which prompts a card asks (cloze numbers come from `kata-render`'s scanner). FSRS schedules worked out from reviews. |
| Store | `store/` | The SQLite database: commands, applying events, read models, merging. |

Inside `store/`:

| File | What it does |
|---|---|
| `mod.rs` | `Library`: opening, commands, `apply_remote`, `events_since`, rebuilding. |
| `apply.rs` | Applying one event to the tables. The only code that changes them. |
| `queries.rs` | Read models: decks with counts, the next prompt, card pages, one card. |
| `state.rs` | Where each card stands: new, learning, mastered or due (see "Card state"). |
| `search.rs` | `browse` and `browse_at`: every card's text searched, filtered by state and deck, a page at a time (see "Search"). |
| `study.rs` | `study` and `next_due`: what each study mode asks, a page at a time, with each prompt's plain answer and multiple-choice options (see "Study"). |
| `render.rs` | The rendered cache: each card's HTML, filled after commit or in idle batches, and read with an on-the-fly fallback. |
| `schema.rs` | Tables and the schema version. |
| `sync_counts.rs` | Counts sync keeps between sessions. |
| `codec.rs` | How values are stored in columns, including clocks as sortable bytes. |
| `snapshot.rs` | A complete, ordered copy of the state, for comparing devices. |

## One command, start to finish

Every command (add a card, review, delete...) runs as **one transaction**:

1. Check what the command needs is live (for example, the deck a card goes into).
2. Start a write transaction and read the clock and this writer's next sequence number from the file (each opening of the library writes under a new random id; see "Writer ids" in the data model). Reading them here, not from memory, means a second program writing the same file is never overtaken.
3. Build one event per change, numbered with the next sequence number. Its clock reading is later than both the device's clock and the latest change to what it changes (see "Merging" in the data model).
4. Apply each event to the tables (`apply.rs`).
5. Store each event in the log.
6. Delete the stored HTML of each card whose kind, front, back, extra or choices changed (`render.rs`).
7. Save the clock.
8. Commit. Every commit is synced to disk before the command returns.

If any step fails, nothing is kept: not the event, not the table changes, not the clock or sequence number.

**After the commit, a small change's cards are rendered, once each** (up to 32 cards, `RENDER_AT_ONCE`). Rendering runs outside any transaction, so a slow render (a long code block) never holds up another program writing the same file. The HTML is then stored in short write transactions, 64 cards at a time, or fewer once a batch holds about 4 MB rendered (a card of many empty choices passes every limit yet renders to megabytes, so such cards are stored one at a time), and only for cards that haven't changed since they were read.

**A bigger change (an import, a large sync batch) returns without rendering.** Its cards render in idle batches: the app calls `rerender` at launch, after an import or sync, and whenever it is idle, until it returns 0. Keep batches small, since the library is busy while one runs: 8 cards of 40-line TypeScript take about 0.1 s, and one card can take up to about 0.11 s (its whole highlighting allowance). Each batch starts where the last one stopped, so a long catch-up doesn't rescan finished cards. `rerender` returns how many cards it looked at. Past the last card it starts a new pass from the first if any card is stale that decodes, which catches any card that went stale behind it (an edit, a rebuild, another program). A card that won't decode (damaged, or from a newer Kata) is skipped; when only such cards remain, `rerender` returns 0. Missing or out-of-date HTML never stops a read: a card that decodes is rendered on the fly. A card that won't decode can't be read either: `card` and `next_prompt` return its decoding error (an unknown kind, say, or choices that aren't a list), as they would with no renderer at all.

**Nothing is lost if the app quits part-way.** The command's own transaction deletes the old HTML, so the cards still to render are simply those with no current HTML, and the next session finds them again. Until a card is rendered, and if rendering fails, it reads correctly: it is rendered on the fly, and it counts in `stale_renders`.

An edit that changes nothing writes no event.

## Events from other devices

`apply_remote` takes a batch of events, also in one transaction. For each event it:

1. skips it if the log already holds it;
2. lets the device's clock observe it;
3. applies it through the **same `apply.rs` code** a local command uses;
4. stores it in the log.

Then, after the commit, it renders each card the batch changed, once, however many of its edits arrived.

Because both paths share one apply step, there is one set of merge rules to get right. The rules never depend on the order events arrive in. Property tests (`tests/convergence.rs`) check this with random actions on three devices and random, partial, repeated delivery.

## The log is the truth

The tables (collections, decks, cards, prompts, reviews, the reviews undone, field clocks) are a **projection**: a view worked out from the event log.

- `rebuild_projection` clears every table and re-applies the whole log. The result equals the tables built event by event; a property test checks that too.
- So a bug in the projection can be fixed by rebuilding, and a rewind (planned) is a rebuild from part of the log.
- `rebuild_projection` also clears the rendered cache; every card then renders in idle batches.
- Some projection columns are copies kept for speed. For example, each prompt holds its card's deck and whether it can be studied, so deck counts need no join. `apply.rs` refreshes them after every change to the card, so a rebuild produces them too.

## Card state

A card is in one of four states, as lists show it:

| State | When |
|---|---|
| Due | A prompt of it can be asked now. Due wins over the rest. |
| Mastered | It asks at least one prompt, and every one has a stability of 21 days or more (decision 40). |
| Learning | A prompt of it has been reviewed. |
| New | None reviewed yet. |

- The first three (its **progress**) depend only on its prompts, so they are kept on the card (`cards.progress`, schema version 4) by triggers on `prompts`. A rebuild sets them too.
- Due depends on the time, so it is worked out when read.
- Deck counts (`mastered`, `learning`, `unreviewed`, `reviewedToday`) come from the same columns.
- A deck gives two due counts: `due` counts prompts (the reviews waiting, which set the time estimate) and `dueCards` counts cards (the number the screens show, so Home, a deck and Browse's Due filter agree when a card is asked both ways).

## Search

`Library::browse(query, after, limit)` lists cards in tree order (each deck's place in the deck list, a deck before the decks inside it, then card id); in one deck it lists that deck's cards and those of every deck inside it, a page at a time.

- **What it takes:** text (every word must match, with case and accents ignored; see "Long searches"), an optional state and an optional deck. Empty text matches everything.
- **The index:** an FTS5 table, `card_text`, with the `trigram` tokenizer (decision 42). It holds the front, back and extra of live cards only, kept by triggers on `cards`. A rebuild fills it again.
- **Typed text is never syntax.** Each word of three characters or more goes to the index as a quoted phrase, so `AND`, `*`, `NEAR(` or a stray quote are only text. Shorter words (counted with accents removed, as the index counts them) are looked for by `kata_has`, a function the core adds to SQLite that folds case and accents as the index does; it has no wildcards. Like the index, it removes marks only from Latin letters (`é` is `e`), and keeps Korean syllables, kana voicing and Indic vowel signs whole; a test compares its folding of every character from U+0001 to U+FFFF with SQLite's. It folds a card's text only when that text holds something to fold, and Chinese, Japanese and Korean text rarely does.
- **Long searches:** only the four longest distinct words go to the index (each costs about 2 ms a page on 35,000 cards); the rest are checked with `kata_has` on the cards it lets through, so every word ignores case and accents alike.
- **Speed:** `cargo run --release -p kata-core --example search_bench` times searches and pages on 35,000 cards in 40 decks, and short words on 35,000 cards of Japanese in one deck, each within 30 ms.
- **Paging:** a page ends with `next`, the position to read on from. Only the first page counts the matches (`total`); later pages skip the count, so scrolling stays quick.
- **A page by row number:** `Library::browse_at(query, index, limit)` reads the page starting at row `index`, with the count. It skips the rows before by their keys only, so it costs about as much as counting them (within 21 ms on 35,000 cards). Lists use it for a jump, and after the library changes, when an old `next` may no longer start the page it did.
- **Limits:** a page holds 1 to 500 rows, and search text is at most 200 characters. Anything else is `InvalidInput`; a bad position is `BadCursor`.

## Days

A day is the user's local calendar day, in the device's time zone. The app sends the zone's IANA name (`Australia/Sydney`, as `Intl` gives it) and an instant with every command that needs a day; the core works out the rest (`day.rs`, with `jiff` and the time zone database built into the app, so every device reads the same rules). A `Day` is built only from a zone and an instant, so its date and edges always agree: it starts at the zone's midnight (or, where a clock change skips midnight, the moment after the gap) and ends where the next day starts, so a day can last 23, 24.5 or 25 hours. The day holding an instant is the latest whose first moment has come: where a clock went back across midnight (St John's, 1987 to 2011), the repeated time belongs to the day the clock reached first, so days follow on with no gap or overlap. Every "today" runs from the start up to the end, never past it: the deck list, today's offer, Flip's new-card slots and the day's time used. Every other midnight (a holiday's first and last, the current cut, an assessment date's morning) is that date's own midnight in the zone, never one found by adding 24 hours.

Holiday and assessment dates are calendar dates, read in the zone the device is in now (decision 104): a date set in Sydney means that date wherever the person is, like an all-day event.

The core says back the day it counted (its date, start and end) with the deck list and today's view, and the app takes every date and midnight from that: Home's date and ready bar, the Done stamps (the day the session finished: the library's date when its day still held at the finish, else the core's day when the summary was read at the end, or only once that read has failed, the first day the library is asked for after the finish; the stamp stays unseen until its date is known, so it never changes once shown, and is kept while the card shows; next review included: `next_due` takes the day and says the date it falls on), and when to read again. The browser only names the zone, since its copy of the database can differ from the core's (Cuba's clocks from November 2026, say).

A zone the database doesn't hold (or `Etc/Unknown`, which a device gives when it can't tell) is refused as `unknownZone`, naming it. The app then counts days in UTC and says so in a notice until the zone is one the core knows: a known, visible fallback rather than a day silently a few hours out. Every read a study session makes (its start, later pages, the check that today's time is up, and the read at its finish) goes through one path, the library's `askToday`: when the core refuses the zone (the device moved before the library read again, even mid-session), the library reads again, taking its fallback, and the read is asked once more on its day. The library's notices share one column at the page's foot, so none covers another, and each page's end is padded by the column's height as measured, so its last rows scroll clear of them; this one, like what opening found, waits while the library couldn't be read, so the line saying so shows alone. Put away, it stays away for that zone, across launches, until a read finds the zone changed. The made-up library works days out the same way from the browser's own copy of the database (`core/zoned.ts`), and the contract scenarios pin zones on clock-change days so the two agree.

## Study

`Library::study(query, after, limit)` gives a session's prompts in order, a page at a time, in the shape of Browse's pages (`next` and `total`). In Flip and Cram, and in any session with a card limit, every page's `total` is what that page and the later ones ask, so a session's count of what is left follows deletions and suspensions made meanwhile. Uncapped practice counts only its first page. Each prompt comes with its card's state, its plain answer (`answer.rs`: Markdown removed, one line of 60 characters at most) and, for multiple choice, its options.

- **What each mode asks:** Flip asks what is due, most overdue first, then new cards. The other modes ask what is due, then what was reviewed longest ago, then new cards. Typed answer, multiple choice and match ask only prompts with a short answer; multiple choice also needs three wrong options. Cram asks everything.
- **New cards in Flip:** up to 20 a day across the library (decision 47), counted from the reviews themselves. A card is begun today when any of its prompts has its first review not undone, on any device, within the day (so one first answered on a clock a day fast is begun on the day its answer is dated, and takes that day's slot); so a card learned on an earlier day takes a slot when its other side is first answered. A card begun today asks its other new sides without another slot, and a due card with a new side asks both and takes one slot. The day's begun cards are worked out once per query (a materialised part of the SQL).
- **One session, one moment:** the cursor carries the time the session began, and every part is fixed by it (due by then; reviewed before then; never reviewed). A card answered during the session moves out of all three, so later pages never ask it again.
- **Cards per session:** `cards` stops a session at that many prompts (decision 49), one for each card in the pile.
- **Options:** a multiple-choice card's own options come first, then other answers from its deck, read from a point fixed by a hash of the prompt, so every device shows the same options in the same order. Two options that would read as the same answer are never both shown. A prompt with fewer than three wrong options is skipped. One read that looks up options for many prompts (counting a whole session) reads each deck's answers once instead; a test holds the two ways to the same options.
- **The deck list says what Review due asks:** `dueCards`; `startedCards` (begun today, a side still new); `newCards` (the new cards it would begin, its share of the slots left); `newTaken` (the same share when Review all hands the slots out oldest card first); `newLeft` (slots left in the library); `treeNewCards` (the new cards Review due on the deck and everything inside it would begin: the tree's first cards up to the slots left, less any due, which isn't the sum of its decks' own). A deck rests when `dueCards`, `startedCards` and `newCards` are all zero.
- **Shared scenarios:** `contract/*.json` tell short stories (add, answer, wait, undo...) and say what the deck list and study pages must show along the way. `crates/kata-core/tests/contract.rs` runs them against the core, and `app/src/core/contract-scenarios.test.ts` against the app's made-up library, so the two count alike.
- **Speed (the bench, 35,000 cards):** a session's first page with 5,000 due in about 1.3 ms; a page 2,000 in, about 1.2 ms (it counts what is left); a practice page, 0.1 to 0.6 ms; `next_due`, 0.01 ms. Multiple choice with every card of the library (46,000 prompts counted) starts in about 150 ms.

## Today's view

`Library::move_deck`, `set_archived`, `delete_tree`, `archived`, `recently_deleted` and `restore_deleted` (`store/organise.rs`) organise decks: a deck can't go inside itself, and the rules for deleting and restoring a tree are in `docs/data-model.md`.

`Library::today(day)` (`store/today.rs`) says what the day offers, read from the settings that sync (`settings.rs`) and every device's answers. With no daily time it is Phase 6's rule: everything due, most overdue first, then the day's new cards. With one:
- **The day's time** is the daily minutes, half (in whole minutes) on an easy day, less what today's answers took on every device (`usedMs`), each counted in full (2 s at least) unless distracted, when it counts as a usual answer of its kind in its deck, so a card left open uses a usual answer's time, not the day. On a holiday, holidays that overlap or follow on counting as one, the day offers nothing and says when it ends (`holidayUntil`).
- **What fits:** each prompt is costed by how long answers like it take (`AnswerTimes`, `store/times.rs`): the mean of recent answers, each counted as 2 s at the least, new prompts' from their first answers, the rest from recent ones. An answer over a minute and over five times the usual one (the median of the same recent answers) is distracted (decision 108): left out of the mean, though it still counts toward having enough answers to price by. Slow but real answers, such as long proofs, count in full. A guessed Again time (too few Again answers yet) is a minute at most. A due prompt's remembered share takes the mean of answers but Again ones, and its share expected forgotten the mean of Again answers. With too few answers but Again ones to measure, and enough seen ones, the remembered mean is the seen mean with the Again share taken out, an Again answer taking 19.38 / 12.38 of a Good one's time (the FSRS simulator's ratio): R = seen / (r + (1 - r) x 19.38 / 12.38), r being the share not Again. Each deck is priced by its own answers in each of these sets, blended with everyone's by credibility weighting (decision 110): a deck with n answers weighs its own mean n / (n + k), as if k of everyone's answers were among its own. Each set has its own k: how much a deck's answers vary about its own mean, over how much decks' means really differ (their variance less the part each deck's own spread gives alone), held to 5 to 500. So decks that differ little next to their own spread keep everyone's price, and decks that clearly differ keep their own. With fewer than two decks of five answers in a set, every deck takes everyone's. A deck's usual answer, which judges its answers distracted, is the middle one of its own and k at everyone's usual, so one stray answer in a young deck can't set it. A deck with no recent answers, or a set everyone has too few answers in to measure, takes everyone's. The same one read gives everyone's times and every deck's. With quick decks and slow ones in turn (about 8 s and 30 s an answer), nine in ten full days' expected time ran about 40% over with one set of times and 12 to 15% with each deck's own; with decks of one speed, a fixed k of 5 widened the spread (p90 3.5% to 5.0%) where credibility weighting keeps it near one set's (4.0%). A young deck's new prompts, priced mostly by everyone's, are most of what is left. Current topics (cards added in the last 14 days, or a deck's until its next assessment) get half the time and older cards the rest; time one side leaves goes to the other. Must-learn prompts come before nice-to-learn ones, due before new.
- **What waits** is said plainly: `niceWaiting`, and `dueLeftOut` when due prompts are left out. Then `Library::catching_up(day)`, read on its own (decision 107), gives the days the due work waiting today takes at this time (until a day's offer holds all of it still to answer, those that come back due again counted), each day shared as the offer shares one, over what waits in the day's order (new cards that come first hold due ones back; easy days and holidays ahead counted). It reads the offer's own rules ahead as well as it can: a part prompt (what comes back is split by share) is taken whole when the whole of it fits; past the first weeks it steps a week at a time, a week too short for any prompt taking one on each of its days with time, and work done within a week ending on the day the week's time reaches its share; current prompts age by local days, as the offer counts them across a change of clocks; and a near deck stays near only while one of its dates is within the near days ahead, then counts as current while another date is coming and otherwise as any other deck's prompts, current or older by when they were added. What waits is priced deck by deck, each deck counting as much as it has waiting: due prompts by the decks of the prompts sampled through them, and new ones by the decks of the current new prompts the offer leaves out, as those come before due work. A topic with no answers of its own yet is priced at everyone's time until it has some. It reads the offer again and then follows the days ahead, so it takes longer than `today`; Home asks for it after the counts and keeps room for its line (the longest it can be), so nothing moves when it comes. Home says it as "Catching up on what's waiting" (decision 106): the promise covers what waits today and its returns, not cards added later.
- **Before a holiday** (from `early_days` before it), `early` lists what falls due while away, soonest first.
- **Before an assessment** (decision 96), its deck's unseen prompts are spread over the days up to its last days (`final_days`) by each day's time (none on a holiday, half on an easy day), those begun today counting, and `plans` says how many minutes a full day takes. The deck is read on its own, so its prompts past today's share leave the rest of the day to other decks. In the last days every unseen one is offered, and with the time the day's other current work leaves, its seen prompts not answered today whose predicted recall on the date's morning is under 0.95 (`final_cards` `likely_forget`) or all of them (`every_card`), weakest first. Weakest first is never worse than either in the simulation, and holds the likely-forget figure when the day's time runs out first. Prompts offered ahead of their time count as neither due nor waiting, and catching up counts a spread at its pace: each day its share joins what waits.

A Flip session's `ask` chooses what it asks: `today` (the offer, with a daily time or on a holiday; else Phase 6's rule), `allDue` (Phase 6's rule whatever the time: a deck's "due in all" and the session's "Keep going"), or `early`. Today's offer and the early list are read again for each page as of the session's start, so answers given meanwhile leave them; a later page also leaves out what the session holds (`StudyQuery.holding`: every prompt it was given, answered or not, as an answer may not have reached the core), and is refused if that holds fewer prompts than the session was given, which would otherwise give them again. Every other page, `allDue` and the other modes included, leaves out what the session holds too, and counts without it, so a card Undo put back while "Keep going" is read is asked once, from where it waits, and doesn't take one of the session's last cards. The cursor keeps no place in the day's order, since a near deck's rank moves when an assessment or a nice mark changes; so nothing is asked twice or passed over however the order moves mid-session. A later page keeps the kind of session its first page began (a daily time changed meanwhile, or a holiday begun at midnight, never strands one). When a `today` session with a daily time runs out of cards, it waits until every answer has reached the core, then reads the day again as of now (decision 109): with minutes left it carries on with what today's offer gives now, as a first page holding everything the session was given, and checks again when that runs out (a read left empty, or failed outright, while Undo put back a card checks again once that card is answered; a page left empty when the day's read offered more, as answers from another device can use the last minutes between the two reads, reads the day once more, and only once); with the time used up it says so and goes on with everything due (decision 94's "Keep going"); with neither, nothing is due and it ends, "Done for today". Either read asks only for what Cards per session has left, as a first read counts its limit from nothing: a session never asks more than its limit, and once that is reached it ends and Home offers the rest. Stopped at its limit, it ends at once, reading nothing more (ending never waits on storage, decision 103), and says "Done for now", which is true whatever is left. So does a session whose reads fail outright when its cards run out, unless the day was read with its minutes used, as whether the day is done is unknown: "Done for today" is kept for a session that ran out because the day's minutes were used or nothing more was due. Home reads `today` with the decks: on each visit, change and focus; then `catching_up` when `dueLeftOut` says it has days to say. The simulator (`crates/kata-sim`) runs the real view over made-up learners for the gate's measures.

## Performance

`cargo run --release -p kata-core --example bench` builds 35,000 made-up cards and times the main paths against the budgets in the roadmap. It exits 1 if any budget is missed. Building the cards leaves them to render in idle batches, as an import does; the bench then times that catch-up and its slowest batch (not budgeted). The cards are spread over 50 decks, so pricing each deck by its own answers is timed with many. With over 10,000 due and a 60-minute day, `today()` takes about 3.9 ms (budget 5 ms), 4.2 ms before a year away, and `catching_up()` about 6.1 ms (budget 7 ms); `decks()` about 5.9 ms (budget 7 ms). With 500 decks nested six deep, `decks()` takes about 6.9 ms (budget 7 ms) and studying a deck that holds 200 others about 3.6 ms a page.

Importing writes each batch of a file's cards (1,000 in the bench) and their answers in one transaction (`import_batch`). A batch, like a sync batch or a rebuild, works out each prompt it touches once, after its events, and writes straight into the transaction it holds rather than a savepoint: SQLite walks a savepoint's in-memory journal again at the end of every statement, so a big batch under one took time growing with its square (600,000 answers: 76 s under one, 16 s without). Importing 35,000 cards takes about 3.4 s (budget 10 s) and 35,000 cards with 600,000 answers about 16 s (budget 25 s); a new device taking in the bench's whole library, 59,309 events, fell from about 9.1 s to 3.2 s with folding once per batch.

An import from a file (`kata-import`) is read, then planned, then applied. Planning writes nothing and is built again whenever a choice changes; it converts every field and folds each new prompt's answers to count what's due, sharing those folds among the machine's cores. Applying writes 500 cards at a time: each batch stores its images (read from the package one at a time, so 2 GB of images never sit in memory) and any field over 256 KB as a text file, rewrites the links, then writes the batch with one `import_batch`. Under Update, whether a matched card has been edited since it last took the file's is checked again inside that batch's transaction, so an edit made after the plan was built is kept. The library is held for one file or one batch, never across the import, so the app stays usable, and Stop between batches leaves only whole ones. `cargo run --release -p kata-import --example plan_bench` times a made-up package the size of a big medical deck (35,000 notes, 70,000 cards, 600,000 answers): read and planned in about 1.7 s (budget 3 s), imported in about 23.5 s (budget 25 s). Most of the import is the core's batch writes, and SQLite's checkpoint and sync at each batch's commit.

## Sync

The `kata-sync` crate keeps libraries in step through a folder the user picks (iCloud Drive, Dropbox, any synced folder). Its files are described in [sync-format.md](sync-format.md). The folder is reached only through the `Folder` trait: `LocalFolder` on a desktop, and a simulated folder in tests that delays, hides, half-writes and copies files.

| File | What it does |
|---|---|
| `folder.rs` | The `Folder` trait, and `LocalFolder`: files written whole, read with a length limit, never through links. |
| `format.rs` | File names, segment and archive encoding, covers, requests, and the ids derived from their contents. |
| `backup.rs` | The daily backup, an export of the library. |
| `transport/mod.rs` | `FolderTransport`: one round, and what it remembers between rounds. |
| `transport/survey.rs` | Listing the folder and reading covers. |
| `transport/coverage.rs` | Which events the listed files claim. |
| `transport/requests.rs` | Asking for events no usable file holds, and answering such requests. |
| `transport/compact.rs` | Packing many small files into one archive, safely. |

`FolderTransport::sync` runs one round:

1. Check `format.json`. A newer format stops the round; one not readable yet lets the round read but not write.
2. Survey the folder: segments, archives with readable covers, and requests.
3. Pull: apply each file not taken in before, a chunk of events at a time. A file not downloaded yet is asked for; one that stays unusable makes a want.
4. Push: publish, as new segments, the events this device holds that no file claims.
5. Ask for the wants, and answer other devices' requests (see sync-format.md).
6. Write today's backup if none exists and the library holds every event the folder claims (a partial one if it doesn't, and neither today nor yesterday has a backup), and keep only the 7 backups this device saw appear last and 4 older ones about a week apart, ages counted in backups appearing (a fresh backup beside today's if today's was written early).
7. Tidy and compact: remove requests whose askers have been gone over 30 days, archives watched a day without their covers, providers' conflict copies of segments and archives beside originals that read whole, request and writer folders seen empty a day, and second-named twins of archives that read back whole; then, past 256 segments or 8 small archives (none holding events a listed request asks for), pack the smallest into one archive and read it back; remove them once the pair has stood a day, read back whole every round.

A round holds the database's write lock only while applying one chunk, so study goes on during sync. Publishing and answering write each file as soon as its events are read, so a round holds about one file's worth (8 MB), however long the history (`tests/publish_memory.rs`). But `Transport::sync` borrows its `Library` for the whole round (a first round can take seconds, and the daily backup reads every event), so the app opens a second `Library` on the same file for sync and studies through the first, telling the transport the study handle's writer id (`FolderTransport::answering_for`) so it answers requests for those events at once, as their writer. What a transport remembers between rounds (files taken in, covers read, requests answered and how far) is kept in memory and rebuilt after a restart, except the rounds spent waiting on files, so short sessions add up, and the order backups appeared in, which the library keeps for the one folder it syncs through (`sync_counts`).

`cargo run --release -p kata-sync --example sync_bench` times rounds on a folder on this disk with 35,000 cards and about 22,500 reviews (57,520 events), and exits 1 if a budget is missed. It holds off compaction, so the second pair of timings is on a folder of over 1,000 segments, one per edit, a folder at its fullest. Measured on an Apple silicon Mac (6 Dec 2026):

| Round | Time | Budget |
|---|---|---|
| First sync into an empty folder | 0.28 s | none |
| A second device's first pull | 2.1 s | none |
| Nothing new | 4.4 ms (8.2 ms with 1,056 files) | 20 ms |
| One edit | 17.9 ms (23.5 ms with 1,056 files) | 50 ms |

The folder then holds 28.3 MB in 6 files: the segments, and a backup of 1.1 MB (gzip).

## The app

The app is a Tauri window (`crates/kata-app`) showing a Svelte frontend (`app/`). It holds no product logic: each command calls `kata-core`.

**Rust side (`crates/kata-app/src`):**

| File | What it does |
|---|---|
| `lib.rs` | Starts the window, opens the library on a background thread so the window shows at once, and registers the commands. |
| `state.rs` | The one library, shared by every command. Commands wait for it to open; if it can't be, why (newer, locked, damaged, disk) is kept for the error screen, and the file is left as it was. |
| `writes.rs` | The write queue (see "Writes leave the page at once"). |
| `queue_test.rs` | Debug builds only: `--queue-test <folder>` for `scripts/quit-test.sh`. |
| `crates/kata-commands` | The commands as plain functions over a `Library`, so they are tested without Tauri and the web demo calls the same ones (decision 98); the app names them `commands`. Ids arrive as text and are parsed with the core's own parsers. The editor's are in its `editing.rs`, and their Tauri wrappers in `editor_commands.rs`. `queued.rs` holds the shapes the write queue answers in and each card's edit record (the stamp rule below), so the app's queue and the demo apply the same rule. `demo.rs` runs any command by name, for the web demo. |
| `crates/kata-web` | The web demo's core: the same commands in a browser worker (WebAssembly), over SQLite kept in the browser's private storage, or in memory where the browser has none. Answers are written at once there, and an editor's edit before the same commands as in the app, or half a second after the last change. Built only for the browser. |
| `names.rs` | Checks a deck or collection name: trimmed, not empty, at most 120 characters, and no control or direction-changing characters. |
| `commands_list.rs` | Every command the webview may call, shared with `build.rs`, so the generated permissions always match. `handlers.rs` registers the same commands. |
| `sync/` | Sync in the app (see "Sync in the app"): `service.rs` runs rounds on its own thread, `schedule.rs` says when, `status.rs` puts where it stands into words, `folder_choice.rs` keeps the folder chosen in `sync.json` (a path, or on the iPhone a bookmark), `ios.rs` asks the iPhone's folder plugin, and `app.rs` ties them to the window. `sync_commands.rs` holds the page's sync commands. |
| `navigation.rs` | Keeps the window on Kata's own pages. |
| `logging.rs`, `launch.rs` | The render log and launch timing. |

**Writes leave the page at once** (decision 78). Answers, undos and the editor's edits are queued in Rust (`writes.rs`) and written in the order queued by one writer thread, which takes the library's lock one item at a time; the page never waits on the disk. An answer keeps the time it was given. An edit waits half a second after its last change, and a newer edit of the same card replaces one still waiting, so typing writes once. An edit sent with a stamp one of the same editor's own writes replaced goes from the stamp that editor's last write gave, so typing just after a save is never taken for a change made elsewhere. That stamp moved on only for the fields the editor wrote, so it never carries another editor's change. Every other edit goes from its own read: another editor's edit of a different field is written all the same, and one that clashes with a change made since (the same field, or the kind and the text) meets that change as one made elsewhere (decision 101). Refusing it changes nothing written, so the queue's own writes still go on from their stamps. Edits kept on quitting anyway name their editor, and the next open applies the same rule; an edit kept by an older Kata, naming none, is taken as its own editor's and goes from its own read. Whether an edit is written is decided field by field (`edit_card_if`), the same for the queue, a kept edit written later in the session, and a replay at opening: it is written when no field it sets has changed since its read, by each field's clock in its stamp, and a change made meanwhile to another field stands beside it. Fields overlap only with themselves, except that the kind and the text (front, back, extra and choices) overlap each other, as the kind says how the text reads: a change of kind meets an edit of any of them, and a change to any of them meets an edit of the kind. The deck and the nice mark stand apart. The stamp a save gives is the read's moved on only for the fields saved, so a change to another field never seen is still met by a later edit of that field. Every kept file already holds each field's clock, so kept edits of any version are decided this way.

- **Checked when queued:** a bad id, key or stamp, or a field past 256 KB, is refused at once.
- **When written:** a fault that will always fail (the card is gone, the deck it moves to was deleted) drops the item and says so (`gone` for an answer, the edit's own error for an edit). A disk or busy fault stops the queue at that item until `retry_writes`, so nothing is written out of order.
- **Reads see writes:** every other command first waits until everything queued before it is written, waiting edits at once.
- **Kept from last time:** writes kept on quitting anyway are written at the next open, before anything queued. An open that can't hold the data folder alone writes none of them. Until Try again finds the folder held, reads that offer cards wait while kept answers are among them, and everything else goes on, this session's own answers and edits included, and opening a card to edit (`card_for_edit`), which offers nothing to answer. A card that kept answers are to is the exception: it waits for them with the same notice and Try again, so answers given before an edit always land before it, never after a change of kind or text that could leave them nothing to answer. The refused read says why (`AnswersWaiting`): `unlocked` counts the kept answers that wait because no lock on the folder can be had here, and the page says Kata couldn't lock its data folder of those alone, so last time's answers wait until it can, while any of this session's own that a fault holds up are counted beside them under their own reason; `elsewhere` when another Kata holds the folder, as when this one stood down for another that took its lock, and the page asks for that copy to be closed. Whether they wait is decided under the queue lock its catch-up ends with, so a Try again can't slip between. Kept edits or undos alone, or a kept file that can't be read, hold nothing up. A kept edit that can't be applied (the card changed elsewhere, or it or its deck was deleted) is kept for the person in `unsaved-writes.not-applied.json`, or, if that file can't be written, alone beside it under a name no other file has, so one path the disk refuses never holds up the writes behind it; a copy already holding the same edit is reused, so a replay stopped and run again never makes a second, and is brought up to date with why the edit wasn't applied and how the card reads now. Only when no copy can be written does it wait where it is.
- **Quitting:** on `RunEvent::Exit` the queue is tried once, waiting edits included; what fails is logged, and the app goes. `scripts/quit-test.sh` quits the built debug app with three answers and an edit queued and checks all four were written.

**Commands:**

| Command | What it does |
|---|---|
| `app_info` | The app's and the library's versions. |
| `decks` | Every deck with its counts, today's on the `day` given as a time zone name and an instant, the instant within 36 hours of now, and that day as counted (see "Days"). |
| `collections` | Every collection. |
| `browse`, `browse_at` | A page of cards, after a position or at a row number (see "Search"). |
| `card` | One card's HTML, state and deck, or nothing if it is gone. |
| `create_deck`, `create_collection` | Make one, with a checked name. |
| `rename_deck`, `move_deck` | Change a deck's name or collection. |
| `study` | A page of what a study session asks, in a mode, in every deck or one (see "Study"). |
| `review` | Queue an answer, timed now; gives its ticket (to undo it by). Returns at once. |
| `retract` | Queue undoing the answer a ticket names, on every device. One never written does nothing. |
| `settle_writes` | Once no answer or undo is left to write, a write has failed, or 5 s have passed: whether answers are still being saved, why the head of the queue failed, and the tickets of answers dropped since last asked (their card went). |
| `retry_writes` | Try the failed write again. |
| `check_typed` | Check a typed answer (at most 1,000 characters) against the prompt's own, with accents counting or not. |
| `next_due` | When something is next due, in every deck or one, with the date it falls on in the `day`'s time zone. |
| `launched` | The webview's first paint (see "Launch timing"). |
| `add_cards` | Add cards to a deck in one change, a multiple-choice card with its own options. |
| `card_for_edit` | A card as the editor shows it, with `seen`: a stamp of its last change. |
| `edit_card` | Save an edit made from the read that gave `seen`. If a field it sets changed since (here or on another device), or the type for an edit of the text, or the text for a change of type, nothing is written and the card as it is now comes back (`changedElsewhere`); if it was deleted, `gone`. A change to another field stands beside it. An edit that changes nothing writes nothing. |
| `edit_card_later` | Queue an edit, as `edit_card` makes it, written half a second after the card's last change; gives the edit's number. Returns at once. |
| `settle_edit`, `flush_edit` | Once the card's edits are written (`flush_edit` writes the waiting one now): what came of the last, with its number. |
| `add_media` | Keep an image (PNG, JPEG, GIF or WebP, at most 20 MB, sent as raw bytes, not JSON); gives `media/<name>` for the card's Markdown. The `kata-media` scheme serves image names only (`is_image_name`), never a text file kept for a long field. |
| `set_deck_language` | Set the language new code blocks in a deck start in. |
| `study_card` | What a mode asks of one card now, each prompt as a session shows it: the editor's preview. |
| `rustfmt` | Format Rust with the computer's own rustfmt, at the editor's width: run as a program with the code on stdin, never through a shell, and stopped after 5 s. Says `missing` where there is none (always, on phones). |
| `clang_format`, `keep_clang_format` | Read or keep the downloaded clang-format (see "Card editor"). Only the pinned file is kept, in the app's data folder, and it is checked again each time it is read. |

Errors come back with a `kind`: `openFailed` (the library couldn't be opened, and why), `badId`, `badName` (with why: `empty`, `long` or `control`), `badInput` (a bad page size, position, search, day or answer), `unknownZone` (a time zone the core's database doesn't hold, with the name sent), `gone` (from `check_typed`, the editor's commands and the naming commands: the card, deck or collection was deleted, or the card no longer asks that prompt, since it was shown; a queued answer whose card went is named in `settle_writes` instead), `tooLarge` (with the field: `front`, `back`, `extra` or `choices` past 256 KB, or an `image` past 20 MB), `notAnImage`, `unreadable` (a file to import, or a backup, that can't be read: what's wrong in words for the person), `answersWaiting` (a read refused while answers given can't be saved yet, with how many and why), `notYet` (refused for now while something else finishes, such as another library opening, an import or a `kata` command at work: words for the person, saying when to try again) or `failed` (anything else, such as a deck that no longer exists, in words for the log).

A review id is written `device:seq` (the event's writer and number), read back only in that form.

**Frontend (`app/src`):** the screens talk to one interface, `CoreApi` (`core/api.ts`). `TauriCore` calls the app's commands; `FakeCore` answers with made-up data, for tests, screenshots and running the screens in a plain browser. One contract test runs against both, so the screens can't tell them apart. The fake follows the core's study rules with simpler schedules (a fixed interval for each grade), and checks typed answers with a port of the core's rules kept for it alone; both run the cases in `core/typed-cases.json`. `nav/` holds the page stack, tabs and sidebar; `motion/` the slides; `styles/tokens.css` every colour, as `light-dark()` pairs; `card/` shows a card's stored HTML after sanitising it again; `home/` the date stamp, ready bar (today's offer with a daily time), the catching-up panel and deck stacks; `settings/` Your time (`workload.svelte.ts`, each change saved as it's made, in order); `list/` long card lists, drawn only near the screen and fetched a page ahead, holding at most ten pages (a page whose start isn't known, after a jump or a change, is read by its row number); `names/` the dialog that names a deck or collection; `review/` a study session (below). `nav/Menu.svelte` is the one small menu every screen uses. The library is read again when the window comes back (or, on a phone, comes back into view) and when the day changes: at the end of the day the core last counted, and within a minute if the clock leaves that day or the device's time zone changes (a flight, say). Each read asks for today in the device's zone as it is then, so counts and deleted decks stay current. A control that goes once its work is done (Try again, once the answers it saved are written) hands focus on to what took its place, or else to the page's title (`nav/stray-focus.ts`), so focus never falls to the page's body.

**Review (`app/src/review`):**

- **The layer** (`Review.svelte`) grows out of the button pressed and holds the session. Closing it reads the library again once the answers are written. Other decks with cards due peek in at the edges (`Peeks.svelte`).
- **The session** (`session.svelte.ts`) reads a page ahead (the next page once five are left), with the day as it is then, so a day that turns mid-session moves the new-card count with it. A forgotten card is asked again after three others, or last. Each answer's time runs from its card being shown to its grade, paused while Kata is out of sight (`visibilitychange`), so a phone locked mid-card doesn't count.
- **Writes** go to the core's write queue, each call sent once the one before it is queued (calls sent together may arrive in any order). "Saving" follows `settle_writes`. A failed write keeps its place and is tried again with the next answer or "Try again". An answer to a card gone since it was shown is dropped and not counted.
- **Undo** puts the last answer back: never queued if it was still waiting to be, otherwise retracted by its ticket.
- **Each mode's part:**
  - `Pile.svelte`: the card on its pile. Flip and cram grade by `FlipActs.svelte` (the buttons), a key, or a drag (pure maths in `drag.ts`: the tint, the 70 px line, the tilt). Cram is flip over every card.
  - `TypedActs.svelte`: the answer field; the core checks the answer.
  - `ChoiceActs.svelte`: four options.
  - `MatchBoard.svelte`: pairs of prompts and answers, six to a board on wide screens and four on phones. A board answers its cards in any order, so undo and skip are off there.
- **Grading in practice:** only right first time is Good.
- **A held key** answers one card: a repeated key never grades, shows, or presses a button.
- **The done card** (`Done.svelte`): the cards answered, mastered counting up from where it began (read again once every answer is written), the time taken, and the next review from `next_due`. The practice modes say how many were right first time.
- **A deck page** asks the core whether each practice mode has anything to ask (`suits.ts`) and, if not, says why in the mode's row instead of opening it.
- **Study settings** (grading buttons, cards per session for each mode, the typed-answer switches) are kept on this device under one key, `kata.study`, read once at start. A value that can't be read falls back to its default.

**Card editor (`app/src/editor`):**

- **A field** (`field.ts`) is CodeMirror with live preview (`live-preview.ts`: Markdown's marks hide except on the lines being edited), Kata's code colours (`tokens.ts`, the ten `kata-render` gives a card, drawn by `styles/code-tokens.css` in cards and fields alike; `editor.css` draws the rest as the prototype does) and a limit in UTF-8 bytes (256 KB; the meter shows from 200 KB). What a field asks of its screen (Tab, Esc, Cmd+Enter, the next cloze number, pastes, images, Format) goes through `hooks.ts`, so one field serves a card and a table cell. CodeMirror's own rules arrive in a `<style>` tag the CSP refuses, so `adopt-styles.ts` copies them into a constructed stylesheet, which the policy allows.
- **One card** (`CardEditor.svelte`): its type and deck (`ChooseCard.svelte`, shared with Many cards), Front above the red rule and Back below, Preview (the core renders it and asks it as review does). A card open to edit hands each change to the core's write queue at once (`saver.svelte.ts`), which saves it half a second after typing stops, or at once on leaving, and before the app quits, never over a change made elsewhere meanwhile. Each edit sets every field changed since the last known save, so a change taken back before its save is known is taken back on disk too. While that change waits for a choice, or a save has failed, leaving asks first: the editor's guard (`leave.svelte.ts`) puts a hold on the page stack (`Router.hold`), drops it once the save resolves, and saves at once when the app goes to the background; review's Done asks the same. Text typed while Add is writing a card starts the next one (`afterAdding` in `draft.ts`: only what was inserted counts; text typed over is kept whole). Preview and a change of type keep the fields, so their Undo stays; switching between One card and Many cards keeps both.
- **Many cards** (`ManyCards.svelte`, rows in `many.svelte.ts`): a table where only the cell in use is an editor (`CellEditor.svelte`), so 500 rows scroll at 60 fps. Rows pasted from a spreadsheet are read by `rows.ts`. Add takes the ready rows and marks what the rest need. An image still being kept when its cell closes goes into the editor open on that cell, or onto the end of the row's text, found by row id.
- **Images** pasted, dropped or picked go to `add_media` and become `![](media/<name>)` (`images.ts`). Both editors' Add waits for images still being kept (`ImagesInFlight`), so one pasted just before Add goes in that card, and one pasted while it is written starts the next; leaving the editor waits for them too.
- **Code blocks** (`code-blocks.ts`) load their language on first use and indent by its own unit. **Format** (`formatters/`) runs on the device and offline: Prettier (JavaScript, TypeScript, JSON, CSS), SQL Formatter, Ruff (Python) and gofmt (Go) as WebAssembly, each its own chunk loaded on first use; Rust by `rustfmt` on a computer; C, C++ and Java by clang-format, downloaded once after asking. Clozes are swapped for placeholders the language can read, and back (`protect.ts`). Where nothing can format, the block is re-indented instead, and the note says so. Each format is one step of Undo, and is dropped if the code changed meanwhile.
- **The clang-format download** (2.6 MB) comes from one address on `cdn.jsdelivr.net`, pinned by version and SHA-256 (`download.ts`, and the same pin in `formatter_store.rs`; a test checks they match). The webview checks the hash before handing it over and the app checks it again before keeping it. A file that doesn't match is never kept or run.
- **Phones** get the tool row (`ToolRow.svelte`) above the keyboard in place of the toolbar. It follows the cursor: in code it holds the language, indent, Format and the symbols a phone keyboard hides. Inside code blocks a field turns off autocorrect, capitals and suggestions (`phone-input.ts`).
- **Settings on this device** (`settings.svelte.ts`): Source mode, the Markdown markers the buttons write, and the width Format fits code to (60, 80 or 100).

**Sync in the app.** Sync runs on its own thread (`sync/service.rs`) with its own `Library` on the same file, opened once the study handle is open, so study never waits on a round; the study handle's writer id is passed to the transport (`answering_for`). A round runs:

- once on opening, and on "Sync now";
- 2 s after writes go quiet: the core tells the app of each write that commits (`Library::on_write`), so nothing is missed whichever command wrote;
- a quarter of a second after the folder changes (a `notify` watch on the Mac; on the iPhone a check every 5 s while Kata is in front, until the folder-watch spike is done);
- when the window comes to the front;
- and every 60 s as a safety net (decision 93). Nothing runs while nothing changes.

The folder is picked in Rust, in the system's own picker (AppKit's `NSOpenPanel` on the Mac), never by the page, and kept in the data folder as `sync.json` with this install's id; it is never synced. On the iPhone a small plugin (`plugins/syncfolder`, Swift) does only two things: it shows the Files picker (`UIDocumentPickerViewController`), and it turns a kept bookmark back into a folder, holding the access the system grants for it. `sync.json` keeps the security-scoped bookmark, not a path; at launch the app resolves it (`SyncHandle::resolve`), keeps a fresh bookmark when the system says the old one is stale, and from then on `LocalFolder` reads and writes the resolved path exactly as on the Mac. A bookmark that no longer resolves makes the folder unreachable: the status says the sync folder is missing, and the choice is kept for when it comes back. The plugin's commands are Rust's alone; the page is granted none of them. Without the iCloud entitlement (a paid membership's), the picker can't open straight at iCloud Drive, so "iCloud Drive" on the iPhone opens Files where it last was, and closing the picker leaves the first launch's question open. Sync files go in a `Kata` folder inside the one chosen. The first launch (decision 70) asks where the cards live, once, while `sync.json` names no choice and the library has never held a change: iCloud Drive (on the Mac, its own folder in `~/Library/Mobile Documents`, shown as "iCloud Drive"), another folder, or this device only. Home then shows a joining device its cards coming in, and reads the library again after each round that brings changes. A folder that has held a `format.json` and no longer does was emptied or swapped: the service writes nothing to it, says `FolderGone`, and waits for the person to choose Use this folder or another. Quitting stops the service after the write queue is settled, and the round in hand finishes first.

The page reads `sync_status`: a state, its line in words ("Synced 2 minutes ago", "Waiting for iCloud", "Kata on another device is newer. Update Kata to keep syncing."), the folder's name (never its path) and the last round's counts. Errors become fixed categories; only folder-relative file names reach the page, and anything else, which can hold a path, goes to the local log. While a round takes changes in, the state counts them (`Syncing { applied, claimed }`, from `FolderTransport::with_progress`): `claimed` is what the folder's files hold beyond the library, the furthest any file reaches for each writer. When another device's newest change is dated more than a day after this device's clock, the status says so and by how much (decision 97, `Library::newest_change_by_others`). It changes nothing, as the core's merge rules already keep a wrong clock from mattering. When a round takes in changes another device made before the latest rewind (an offline device's work, which comes in on top of it, decision 92), the status says so until a newer rewind (`Library::change_mark` before the round, `Library::late_for_rewind` after; the rewinding device's own earlier changes don't count).

The Sync and backups page (opened from You) shows that status, and holds Rewind, export and images no card uses, each through its own commands (`library_commands.rs`): `rewind_points`, `rewind_preview(point)`, `rewind(point)` with `rewind_progress` polled meanwhile, `rewinds` (each done rewind with the point that undoes it, from `Library::undo_point`), `export_library` (the Mac's save panel opens from Rust, the page gets back only the file's name; the export is written beside it and put in place once whole. The iPhone has no save panel: the export is written to a temporary folder of its own, then the Files plugin's Save to Files saves a copy where the person chooses, and the written file goes once it answers; the library is free again before Files opens), `unused_media` and `remove_unused`.

It also lists the daily backups (`backups`, from `kata_sync::backup::list_backups`: the sync folder's, or with no folder chosen the library's own folder's, as a library kept on this device only still backs up each day through `DeviceBackups`). `restore_backup(id)` builds a backup into a library of its own in `libraries/<uuid>/` inside the app's data folder, kept on this device only; the images its cards use are hard-linked from the open library where this device has them (copied where a link can't be made), so removing images in one library leaves the other's, and any missing are counted. The list of libraries is `libraries.json` in the data folder (the main library is the data folder itself), and launch opens the one open last. `open_library(id)` (`libraries::switch`) is refused while writes wait; otherwise it stops sync, opens the other library under a writer of its own, holds its folder, puts it in place of the open one and starts sync again on it, and the page reloads. The page knows backups and libraries only by ids Rust hands out and looks up in its own lists; an id is never joined to a path.

**Security model.** The webview is treated as untrusted, since cards come from other people:

- It may call only Kata's own commands, listed in `capabilities/default.json`: none of Tauri's own (menus, paths, windows), and nothing that reaches files, the shell or the network. A test reads what the build compiled (every capability file, and any written inline in `tauri.conf.json`) and fails if any permission isn't one of Kata's commands.
- The CSP allows only the app's own scripts, styles, images and fonts, and the library's own images through the `kata-media` scheme: no inline or remote script, no `eval`, no frames, no forms. WebAssembly may compile (`'wasm-unsafe-eval'`, for the code formatters); script text still can't run. The webview may fetch only its own files and the one clang-format file on `cdn.jsdelivr.net`, named in full (checked by hash before it is kept). A test checks each directive, in both the release and the development policy.
- **Images** reach the webview only through the `kata-media` scheme (`media_scheme.rs`): `kata-media://localhost/<name>`, or `http://kata-media.localhost/<name>` on Windows and Android. It answers only for a stored image's exact file name (64 lower-case hex digits and a kept type's extension), with its type and `X-Content-Type-Options: nosniff`, and 404 for anything else, so no address in a card reaches another file. The webview's sanitiser turns `src="media/<name>"` into that address and drops any other image address.
- Navigation is limited to the bundled frontend (and the dev server in dev builds), so a link in a card never loads a site in Kata's window.
- Card HTML is sanitised by the core when rendered, and again in the webview before it is shown.
- Commands take only ids from the webview, parsed by the core; a bad one is an error, never a panic. A typed answer longer than 1,000 characters is refused before it is checked.

## Launch timing

The app times each launch from its start (`run`) and writes one line to `launch.log` in its log folder (on a Mac, `~/Library/Logs/au.ben-dev.kata/`) once three marks are in: the library opened or failed to (`library_open_ms`), the first library command answered (`first_answer_ms`) and the first screen painted (`first_paint_ms`). The webview reports its paint once, through the `launched` command, after the frame following its first screen; that command takes nothing from the webview, and only its first call counts. The log is set aside as `launch.log.1` at 64 KB, so it never grows without bound. The budget is first paint within 1 s on the Mac; the iPhone's is 0.5 s.

## Builds

- `scripts/check.sh`: formatting, lints, tests and the dash check.
- `scripts/check-web.sh`: builds the core, the commands and the web demo's core for the browser (`wasm32-unknown-unknown`). Needs Homebrew's LLVM for SQLite's C code.
- `scripts/launch-time.sh`: launches the built Mac app 5 times and prints each launch's timing (see "Launch timing").
