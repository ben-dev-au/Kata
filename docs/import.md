# Importing

Kata reads other apps' flashcard files on the device. Nothing is uploaded. You choose a file (or drop one on the window, or paste text), Kata shows a plan of what importing it would do, and nothing is written until you press Import.

The code is in `crates/kata-import` (reading and planning) and `crates/kata-app/src/import_*.rs` (the commands and the session that holds an import between screens). The screens are in `app/src/import/`.

## Formats

| File | From | What comes in |
|---|---|---|
| `.apkg`, `.colpkg` | Anki, modern and legacy | Cards, decks (with `::` sub-decks as decks inside decks), images, review history, suspended cards |
| `.mochi` | Mochi, `data.json` (Transit) or `data.edn` | Cards, decks, attachments, review history |
| `.csv`, `.tsv`, `.txt` | Quizlet's "Copy text", Brainscape, Noji, StudySmarter, any spreadsheet | One card per row |
| `.xlsx` | Excel and anything that saves it | The first sheet's cells, one card per row |
| `.md` | Obsidian's flashcard plugins | `Question::Answer`, `Term:::Meaning` (both ways), a paragraph then `?` (or `??`) then the answer, and `==highlighted==` text as a cloze |
| Pasted text | Anywhere | As a `.txt` file |

For rows of text, Kata works out the separator from the text itself and guesses which column is the front, the back, extra text and tags from a header row when there is one. The plan shows the first rows and lets you change what each column holds.

### How text is read

- **Rows.** A `.csv` or `.tsv` file has one row per line; a quoted cell may run over several lines. Other text is split at Quizlet's `####` row marker when it has one outside a quoted cell. A single line holding two or more `;` (and no tab) is split at each `;`, as Quizlet's other custom export writes it. Anything else has one row per line.
- **Columns.** Commas in a `.csv`, tabs in a `.tsv`. Other text takes the separator most of its lines share: a tab, a comma, a semicolon, or ` - `. With none, it's a tab.
- **A header row** is read as column names only when it is short and names two things Kata knows: front, back, question, answer, term, definition, tags or a language, say. One known name beside a column left unnamed also counts. A word list can start with "front" or "a", so one name alone isn't enough: a wrong guess would lose a card, where a missed header only adds one you can delete.
- **With a header,** each named column takes its role. Only names Kata knows steer the guess. If none is named for the front, the first unnamed column is the front, then, beside a column named for the back, one named for a language or for something like a word (`Japanese,Reading,Meaning`, `Phrase,Reading,Meaning`), then the first of two named for the back (`No.,Reading,Meaning`). If none is named for the back, a column named for a language is the back (`Word,English`), then an unnamed one, then the second of two named for the front (`Word,Kanji,Lesson`). Otherwise the first column left is the side. Other columns are extra text. Columns naming a note type, a deck or Anki's `guid` are left out.
- **Anki's "Notes in Plain Text" export** starts with `#key:value` lines, and Kata reads them:
  - `#separator:` (tab, comma or semicolon);
  - `#html:`, saying whether every cell is HTML; without it, each cell is judged by what it holds;
  - `#columns:`, the columns' names;
  - `#tags column:`, `#notetype column:`, `#deck column:` and `#guid column:`. The tags become tags, and the rest are left out.

### Markdown notes

- Headings, and paragraphs with no card in them, are passed over.
- Fenced code belongs to the paragraph it's in, and a marker inside it (`::`, `?` or `==`) never makes a card.
- `::` inside inline code or a highlight doesn't split a line.
- A highlight needs text: `==` with nothing between, or with a space or `=` just inside it, is no highlight. So `1 + 1 == 2` stays as written.

## The plan

Planning writes nothing. It is built again whenever a choice changes. The plan is one table: a row for everything, then each deck, the decks inside it, and its cards. Each row has:

| Column | What it says, and what you can choose |
|---|---|
| The box | Whether its cards come in. A line in it means some do |
| To check | How many of a deck's cards lack a side, or their hidden parts, and stay out until you settle them. It shows beside the deck's name while there are any, and opens the first; the deck's others follow it |
| Cards | How many come in |
| Collection | Where its decks go: no collection, a new one, or one already here. At first, none, or wherever the file's cards already are. "One for each top deck" on the first row gives each its own |
| Card type | Basic, Reversed, Typed or Cloze; and, for a deck, which part of the card each field of its types goes to (Front, Back, Extra, Tags or Leave out) |
| Text | Whether typed signs such as `**bold**` are read as Markdown or shown as they are. Only for files that can hold either |
| Tags | The tags its cards come in with. Add one to them all, or untick those you don't want |

**The nearest choice wins.** A choice on a row holds for everything inside it. A choice on a deck inside it, or on one card, holds over that. A row with a choice of its own can go back to following the row above it.

- A tag added on a row and left out further in is left out there.
- Fields are chosen once for each card type, for the whole file.
- Only a card with a cloze in it can be Cloze. Others keep their own type.
- A deck sent to a different collection from the deck it is in comes out of it, as a top deck. If the collection holds another of its name from the same file, it is told apart by a number ("Verbs 2"). A deck in no collection is told apart in the same way from one here of its name that the file has no cards in, even one made after the table was shown. Of two here with one name, new cards join the one holding the file's others.
- A card already here stays in its deck. It takes a type, text or tag chosen only when this import writes its fields; until then its row shows it as it is here, with the tags it has here, and can't be set.

Press a card to see how it will look with things as they are chosen. Its pictures show once it is imported: until then they are only in the file.

Above the table are the counts: cards, reviews, images and suspended cards, or, for a file imported before, what is new, changed and already here. Below it is what can't come in, and why.

**Your choices are remembered** on the device, by the file's name without its date, for the last 20 files. Importing that file again starts from them, and "Start fresh" lets them go. Where decks were sent is only remembered until the file has come in whole. From then on, cards go wherever the ones already here are.

When the import is done, each collection the cards went to has a button to open it, as do the decks in none.

## What's kept and what isn't

**Kept:**

- Every Anki field, converted from HTML to Kata's Markdown. HTML is parsed as a browser parses it, but nothing in it runs: scripts, styles and event attributes never reach a card. A table too complex for Markdown is kept as plain HTML, and its images are stored and listed as any other.
- Markdown typed into Anki, kept as the Markdown it is. A note type is read this way when its name or templates say so (one that loads a Markdown reader, say), or when more than half its notes hold a fence, code between backticks or bold between stars typed by hand. Headings and bullet lists count too, but plain notes have them as well, so with those it takes three quarters, and at least three notes. Only the fields a card shows are judged. In a type read as Markdown, a field the template shows as code stays code unless it starts with a fence, or most of the type's notes hold there a fence, or code between backticks or bold between stars and nothing that reads as a program. So a `#` comment is never read as a heading. Lines pasted in a code font become one block of code by the same test. A picture among code goes after it. The lines, indents and `<` that Anki's editor saves as HTML become plain text again; bold, lists and images added with its buttons become Markdown, except in code. Images typed as Markdown are linked to the file's pictures. A `<` outside code that would open a tag is escaped, so it shows.
- Every Mochi field, already Markdown, kept as it is, except: hidden text `{{1::x}}` becomes Kata's `{{c1::x}}` and `{{x}}` takes the next number, attachments are linked to the stored files, sounds are left out and counted, and a link to another card (`[[text|id]]`) becomes its text.
- Code blocks, with their language taken from the field, the deck's name, or a guess, in that order. A picture inside code goes just after it.
- Maths: `\( \)` and `\[ \]` become `$ $` and `$$ $$`.
- Images (PNG, JPEG, GIF, WebP and SVG, up to 20 MB each), stored by their hash. An SVG is kept without anything that could run or load something, so one that moves is still. One that uses its own parts over and over, asking for far more drawing than it holds, is refused, as it could freeze the app. What a picture writes out itself is never too much. An image written into a field as a `data:` address is stored the same way.
- A field over 256 KB is kept whole as a text file beside the card. The card shows its opening and a "Show all" link, which opens the whole text as plain text.
- Review history: each Anki answer graded 1 to 4, with its own time and duration. Where one note made several cards in Anki, a Kata card takes the answers of the card that asked its question: where the first asked only with a sound, which Kata doesn't keep, that is the next one that asks in words. If none of them asked just that, it takes the first's. A card already here that keeps its own fields goes on with the Anki card it has followed, on each side; one that followed a sound moves to the card that asks its question. Kata works out each card's schedule from its answers with its own FSRS; Anki's scheduling settings aren't carried over. Answers dated after the import starts move back to it, in order, and the summary says how many.
- Anki's image occlusion notes, as picture cards: one card for each note, with its shapes, its header as the question, and each shape's progress on the box it becomes. Shapes joined in Anki stay joined, and "Hide All" or "Hide One" stays as it was. A picture card stays one: its kind can't be changed on the plan.
- Notes from the older Image Occlusion Enhanced add-on, which makes one note for each part of a picture. They're joined into one picture card for each picture, each part's progress on its own box. What the parts say with their answers may differ: the card keeps each different text once. A part shown with another question (another header, say) becomes a card of its own. In "Hide All", a part with no card in the file still covers.
- Suspended cards: a Kata card is suspended when all its Anki cards are. A card suspended on one side only comes in unsuspended and is listed.

**Not kept, and listed in the summary:**

- An image occlusion note whose picture or shapes can't all be read (one from the add-on with labels typed on the picture, say), or whose picture isn't in the file, or is only shown with the answer: brought in without them, it would drop a question silently, or ask about nothing. The same goes for a note with one of these shapes in an ordinary cloze type.
- Sounds and video, and images over 20 MB.
- Images a card shows but the file doesn't hold. A card already here keeps its own pictures and takes the file's words; if Kata can't tell which picture goes where in the new words (one beside a picture was swapped for another, say, even to mend its spelling; making one bold is fine), the card stays as it is, and is counted with what was left out.
- A custom card template's layout and styling. Its fields come in; its look doesn't.
- Anki's manual reschedules and resets (answers with no grade).

**Left out, and counted on the plan:** notes over the field limit, notes with no cards, cloze notes with no cloze, empty fronts or backs, repeated rows, rows already here, and rows whose card you deleted here (they stay deleted unless you bring them back). So are Mochi cards with no id: a card that can't be matched again would come in twice on the next import, or match the wrong card.

## Importing again

Anki and Mochi cards are matched by the file's own ids, kept on each imported card. A first import never asks anything. When a file matches cards already here, the plan asks how to bring it in:

- **Update** (chosen at first): new cards are added; cards the file changed take its changes, unless you've edited them here since, which keep your edit and are listed.
- **Replace:** new cards are added; cards the file changed take its version, and so does every card you edited here.
- **Read every card again:** new cards are added; every matched card is made again from the file, changed or not, unless you've edited it here since. Use it to mend cards an older Kata read badly. Only cards that come out different are written, an older file never takes back what a newer one gave, and a file exported without its pictures never takes away the ones here.
- **Add new only:** matched cards are left as they are, but for the parts of a picture below.

A picture made with the older add-on may have its parts in several files, as each part was a note. In all four ways its card gains the parts it lacks, with their progress, tags and what they say with the answer, even from an older file, and never loses one the file doesn't have. If you've edited the card here since, only Replace adds them.

A part stays on the card here that already asks it, however the file groups the parts. So if you give one part another header in Anki after importing, its card keeps one header, and a part whose card you deleted here doesn't come back on another. A part you copied in Anki, with another header or other words, is a card of its own. A new part under the header of a card you deleted stays out with it.

In all four, progress and history stay. A matched card takes only the answers the file gained since the last import, and any of the file's answers it holds only as undone: after rewinding past an import, importing the file again brings its answers back (an answer you undid by hand comes back too, if it was one of the file's own). The plan counts them with the new answers. A card you deleted in Kata stays deleted unless you tick "Bring back", and a card the file no longer has is never deleted.

**Import a file on one device.** Sync then carries it to the others. Two devices that import the same file before either has synced each add its new cards and answers, so after syncing they show twice. (See the data model's note on answer marks.)

Text has no ids, so each card from a file's row or note is marked with a key made from the file's name and the row's own cells, whatever each column is taken for, leaving out its tags, deck, note type and id so retagging or renaming a deck where the file came from keeps them (`row:` then both hashed; a note's key is its text). A repeat download's copy mark (`words (1).csv`) is left out of the name. Importing the file again skips every row whose key a card here holds, however that card reads now: edited here, moved to another deck, or with its long back or images stored apart. A row whose card you deleted stays deleted. A row changed in the file is a new row, and comes in as a new card. The new cards go to the collection holding most of the file's rows already here. Pasted text has no name, so it is never matched.

**Archived places come back.** An import that adds to or updates an archived collection or deck restores it from Archived, with any archived deck above a card it writes, and the plan says so first ("Importing restores Biology from Archived."). A file with nothing new restores nothing. An archived deck's rows still count as here, so text is never brought in twice.

## Stop, quitting and crashes

Cards are written 500 at a time, each batch with its images, text files and answers in one transaction. Stop finishes the batch in hand and leaves the rest; the summary says how many came in. Quitting mid-import or a crash leaves the same whole batches. Importing the file again the same way finishes the job.

The library is held one batch at a time, never across a whole import, so the app stays usable while it runs. Leaving the Import screen mid-import lets it carry on to its end; the library shows its cards when it's done, and opening Import meanwhile shows its progress again. One import writes at a time: a second can't start until the first ends, and a plan made before another import wrote is made again before it can start, so the same cards are never added twice. A bug that stops the import part way ends it as failed, keeping the whole batches before it.

## Limits

An untrusted file is read within these limits, each checked as bytes are read or rows counted, never taken from a header. Past a limit, the import stops with a plain message and nothing is written.

| Limit | Value |
|---|---|
| The file | 4 GB |
| Everything unpacked from it | 8 GB |
| One entry, unpacked | 100 times its packed size |
| Notes | 1,000,000 |
| Cards | 10,000,000 |
| Answers | 10,000,000 |
| All the text: every note's fields, tags and id; a text, sheet or Markdown file; and what a Mochi file's or a sheet's short codes stand for | 1 GB |
| One note's fields, tags and id | 20 MB (a larger note is skipped and listed) |
| Cells a sheet makes, the empty ones before a far column included | one for each byte of the sheet |
| Deck levels | 16 (a deck nested deeper sits at the 16th level, under its top 15) |
| Imports open at once | 8 (opening another lets go of the oldest not running) |
| One query on the file's database | 60 s |

The SQLite database inside an Anki package is unpacked to a scratch folder and opened read-only, and checked before it's read. Anki media is read by its numbered entry, Mochi attachments by their name inside the file, and each is stored by its hash, so nothing in a file names a place on the device. Each import has its own scratch folder, removed when it's done and on the next launch.

## Files never reach the page

A chosen file reaches the app in 8 MB chunks; a dropped file's path stays in Rust. A dropped Anki or Mochi file is read where it lies, and opened again to import: if it has moved, or its size or modified time changed, since the plan read it, Import writes nothing and says "The file has moved or changed since it was read. Drop it again." The page only knows an import by its number, and sees the plan and its cards' text, never a path or the file's bytes.

## Speed

A package the size of a big medical deck (35,000 notes, 70,000 cards, 600,000 answers) is read and planned in about 1.7 s (budget 3 s) and imported in about 23.5 s (budget 25 s). See `docs/architecture.md`, Performance, and `cargo run --release -p kata-import --example plan_bench`.

## Fuzzing

`cargo run --release -p kata-import --example fuzz -- <target> <seconds>` mutates the test fixtures where their structure lives (rows and cells of the SQLite tables inside a package, the XML inside a sheet, the JSON inside a Mochi file, and their raw bytes) and reads and plans each result. The targets are `anki`, `mochi`, `text`, `xlsx`, `notes` and `convert` (one field's HTML to Markdown), or `all`. A panic, a read slower than 5 s, or more than 512 MB held is a finding: its input is saved under `target/fuzz-findings/<target>/` to become a test. It runs on the stable toolchain; `cargo fuzz` (coverage-guided, nightly) can be added beside it.
