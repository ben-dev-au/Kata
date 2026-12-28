# Contract scenarios

Each JSON file here is a short story told to a library, with what its deck
list and study pages must say along the way. Two runners tell every story:
`crates/kata-core/tests/contract.rs` to the Rust core, and
`app/src/core/contract-scenarios.test.ts` to the made-up library the app's
tests and screens use. When both pass, the made-up library counts as the core
does.

A story starts on an empty library at `start` (an RFC 3339 instant; an hour
into 3 December 2025 UTC unless given), and its days are those of `zone` (an
IANA time zone name; `UTC` unless given). Each call asks for today in that
zone as the clock says then, so a story on a clock-change day reads that
day's real edges.

| Step | What it does |
|---|---|
| `{"deck": "A"}` | Make deck A. |
| `{"add": {"deck": "A", "kind": "basic", "count": 3, "back": "..."}}` | Add cards, numbered from 0 across the story; fronts `Q0`, `Q1`, ...; backs `a0`, `a1`, ... unless `back` is given. |
| `{"answer": {"card": 0, "key": "front", "grade": "good", "durationMs": 25000}}` | Answer one prompt in Flip; the answer took `durationMs` (10,000 unless given). |
| `{"answerElsewhere": {"card": 0, "grade": "good", "durationMs": 50000, "at": 0}}` | Answer a card's front on another device, `at` ms from now (0 unless given), and sync both ways. |
| `{"edit": {"card": 0, "kind": "cloze", "front": "..."}}` | Edit a card from a fresh read, as the editor saves: any of `kind`, `front` and `back`. The save must go through. |
| `{"read": {"card": 0, "as": "mine"}}` | Read a card to edit, as an editor page does, and keep its stamp as `mine`. |
| `{"editFrom": {"card": 0, "read": "mine", "back": "...", "outcome": "saved", "as": "mine"}}` | Edit a card from the read kept as `read`, setting any of `kind`, `front` and `back`. What came of it is `outcome`: `saved`, `changedElsewhere` or `gone`. A saved edit's new stamp is kept as `as`, if given. |
| `{"suspend": 2}` / `{"delete": 2}` / `{"restoreCard": 2}` | Suspend, delete or bring back a card. |
| `{"addDraft": {"deck": "A", "kind": "basic", "count": 2}}` | Add cards as an assistant's drafts, numbered as `add` numbers them. |
| `{"suggest": {"card": 0, "front": "..."}}` | An assistant suggests a change to a card: any of `front` and `back`. |
| `{"keep": [2, 0]}` / `{"discard": [3]}` | Keep or discard these cards' drafts and suggested changes. |
| `{"deckField": {"deck": "A", "assessments": ["2027-03-01"], "nice": true}}` | Set deck A's assessment dates (`YYYY-MM-DD`, kept sorted and once) or its nice-to-learn mark, or both. |
| `{"nice": {"card": 0, "value": true}}` | Mark a card nice to learn, or not. |
| `{"setting": {"name": "daily_minutes", "value": 20}}` | Set a setting that syncs (see `docs/data-model.md`, "Settings"). |
| `{"undo": 0}` | Undo the story's first answer (answers count from 0, in the order given). |
| `{"wait": 3600000}` | Move the clock on, in milliseconds. |
| `{"zone": "America/New_York"}` | From now on, ask for days in this zone, as a device flown there would. |
| `{"mark": "before"}` | Keep the newest rewind point under this name. |
| `{"rewindTo": "before"}` | Rewind to the point kept under this name. |
| `{"collection": "Uni"}` | Make a collection called Uni. |
| `{"moveDecks": {"decks": ["A", "B"], "collection": "Uni"}}` | Move decks together: to the top of `collection`, inside the deck `parent`, to a `newCollection` made for them, or, with none of these, to the top of no collection. `refused` when it must be refused, and nothing move. |
| `{"renameCollection": {"collection": "Uni", "to": "University"}}` | Rename a collection; the story goes by the new name after. |
| `{"archiveDecks": ["A", "B"]}` | Archive decks together. |
| `{"deleteDecks": {"names": ["A", "B"], "decks": 3, "cards": 4}}` | Delete decks together, taking this many decks and cards. |
| `{"deleteCollection": {"collection": "Uni", "keepDecks": false, "decks": 2, "cards": 1}}` | Delete a collection, with its decks or without, taking this many. |
| `{"restoreCollection": "Uni"}` | Bring a deleted collection back, with what its delete took. |
| `{"decks": {"A": {"newCards": 15}}}` | The deck list's row for A has these values; `parent` and `collection` are given by name. |
| `{"study": {"deck": "A", "mode": "flip", "cards": null, "asks": 20}}` | The session asks this many prompts (`deck` null for the whole library). Read in pages of 4; each counted page says what's left. |
| `"cardsAsked": [0, 2]` (in `study`) | Optional: the card numbers asked, as a sorted set. |
| `"ask": "allDue"` (in `study`) | Optional: what Flip asks, `today` (the default), `allDue` or `early`. |
| `"holding": [1, 3]` (in `study`) | Optional: card numbers whose fronts the session already holds, as after an Undo; no page asks them, and the counts leave them out. |
| `{"today": {"offered": [3, 0], "early": [1], "budgetMs": 300000, "catchingUpDays": null, "niceWaiting": 2, "holidayUntil": null}}` | Today's view offers these cards' prompts, in order. The other keys are optional checks of the same view: `catchingUpDays` as the catching-up read on its own after it gives (and `dueLeftOut` agreeing with it), `early` as card numbers, `holidayUntil` as a day count from 1970, `plans` as `[{"deck": "A", "newPrompts": 30, "until": "2025-12-07", "minutesADay": 3}]` (decks by name). |
