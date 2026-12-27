# Other apps, the `kata` command and assistants

Kata can be reached three ways, all on your own computer:

- **The local server**, for apps built for AnkiConnect (Yomitan, Obsidian_to_Anki) and for scripts.
- **The `kata` command**, for a terminal.
- **Kata's MCP server**, for an assistant such as Claude Desktop or Claude Code.

All three share one set of operations. The code is in `crates/kata-api` (the operations, the server and the AnkiConnect door) and `crates/kata-cli` (the command and the MCP server). The screen is Settings › Connections (`app/src/pages/Connections.svelte`).

## Turning it on

The local server is off until you turn it on in Settings › Connections. That page shows:

- **Let other apps use Kata**: the switch, and its state in words ("On, at 127.0.0.1:8765").
- **Port**: 8765 by default, the port AnkiConnect tools try first.
- **Key**: 64 hexadecimal characters, hidden until shown. **New key** shuts out every app holding the old one.
- **Allowed addresses**: apps and web pages that may use AnkiConnect actions without the key (see below).
- **Cards from assistants** and **Cards from other apps**: whether new cards arrive as drafts or straight in.
- **Set up an assistant**: the lines for Claude Desktop and Claude Code, each with Copy.
- **Install the kata command**: links `~/.local/bin/kata` to the copy inside Kata.

The settings live in `connections.json` in Kata's folder, readable only by you. The `kata` command reads the key from there.

## Safety rules

Every check is made before a request's body is read, in this order:

1. **Only this computer.** The server listens on 127.0.0.1. A request whose `Host` isn't `127.0.0.1:<port>` or `localhost:<port>` is refused (403), so a website can't reach it by pointing its own hostname here.
2. **No key in the address.** A path holding `key=` is refused (400), so a key never lands in a log.
3. **Who may connect**, by the request's `Origin`:

   | Origin | Allowed? | Key needed? |
   |---|---|---|
   | None (the `kata` command, a script) | Yes | Yes |
   | A browser extension (`chrome-extension://`, `moz-extension://`, `safari-web-extension://`) | Yes | Yes |
   | An address on the allowed list | Yes | No, for AnkiConnect actions only |
   | `null`, or any other web page | No (403) | |

   A web page can't claim an address that isn't its own, but any program on this computer can send any `Origin`, so it can claim a listed address and use AnkiConnect actions without the key. For your own programs that changes little: they can already read Kata's folder, the key included. A program another account on the same computer runs can't read your key, but can reach the server and claim a listed address: it can then add, read, change and delete your cards and bring Kata's window forward, and, claiming a listed address that isn't a web page (such as `app://obsidian.md`), have Kata keep an image from a file of yours by its path, which also tells it whether a file is at that path, whether Kata can read it, and whether it is an image. So list addresses only on a computer no one else signs in to.

4. **The key.** Kata's own operations need `Authorization: Bearer <key>` (401 without it). AnkiConnect actions carry it in the body as `"key"`.
5. **Size.** A body needs `Content-Length` (chunked bodies get 411) and may be at most 64 MB (413; the `kata` command says so before sending). Each field may be at most 256 KB, and each image 20 MB.

Other limits:

- At most eight requests at once.
- Ten seconds to send a request.
- One request per connection.

A refusal before the key is checked says nothing about the library.

## Kata's own operations

`POST /v1/<op>` with the operation's params as the JSON body. Add a `Kata-Assistant: <name>` header to act as an assistant (its cards follow "Cards from assistants", and it can't `import`, `keep` or `discard`: those are the person's); without it, the request acts as the `kata` command, and its cards go straight in. The header is the tool's own word: it keeps a well-behaved assistant's cards waiting for you, but it can't stop a program that holds the key and leaves it out.

A failure answers `{"error": {"kind", "message"}}`, plus `"field"` inside it for one too large. The kinds are `badInput`, `notFound`, `tooLarge`, `unsupported`, `busy` and `failed`.

For example, the first five cards due in one deck, with the key copied from Settings › Connections:

```sh
curl -s http://127.0.0.1:8765/v1/find \
  -H "Authorization: Bearer $KATA_KEY" \
  -d '{"query": "deck:Rust is:due", "limit": 5}'
```

The `kata` command does the same with `kata find "deck:Rust is:due" --limit 5`, and needs no key.

| Op | Params | Answers |
|---|---|---|
| `decks` | none | Each deck's id, path (`A::B` is B inside A), cards and cards due |
| `createDeck` | `path` | The ids of the decks made; any missing deck above it is made too |
| `find` | `query`, `after`, `limit` | A page of cards (`cards`, `after`, `left`) |
| `card` | `id` (whole, or the first 8 characters or more when no other card shares them) | One card in full |
| `addCards` | `deck`, `cards` (at most 1,000), `draft` (`source`, `passage`) | The new cards' ids |
| `editCard` | `id`, `edit` (any of `deck`, `kind`, `front`, `back`, `extra`, `choices`, `nice`, `tags`), `suggest` | `waits`: true when it went to Drafts, false when straight onto the card; `draft`: true when the card is itself a draft, which takes the change at once and stays one |
| `addMedia` | `name`, `bytes` (base64) | The image's link for a field |
| `import` | `path` (a full path), `how` (`update`, `replace`, `readAgain` or `addNewOnly`) | What the import added and updated. Rows of text, a sheet or Markdown notes that are here already stay as they are, whichever `how` |
| `keep`, `discard` | `ids` | What was kept or discarded |
| `deleteCards` | `ids` | Done; the cards go to Recently deleted |
| `setTags` | `ids`, `add`, `remove` | Done |
| `moveCards` | `ids`, `deck` | Done |
| `tags` | none | Every tag in use |
| `duplicates` | `fronts`, `deck`, `children` | For each front, whether a card has it already |
| `browse` | `query` | Opens Browse on that search in Kata's window |
| `findIds`, `cardsByApiId` | `query`; `ids` | Cards by the numbers AnkiConnect tools know them by |

A card is `{kind, front, back, extra, choices, tags}`. The kind is `basic` (the default), `reversed`, `cloze`, `typed`, `multiple_choice` or `picture`. Fields are Markdown. A picture card's front holds its picture and its boxes (see [Rendering](rendering.md#picture-cards)); one with no picture, no box, or a box Kata can't read is refused, saying which.

### Search

Words, `"quoted phrases"`, `deck:Name` (with the decks inside it), `front:`, `back:`, `tag:`, `is:new`, `is:due`, `is:suspended`, and `-` before any of them to leave those out.

## AnkiConnect

Any `POST` other than `/v1/...` is the AnkiConnect door, in AnkiConnect's version 6 shapes: `{"action", "version", "key", "params"}` in, `{"result", "error"}` out.

| Action | What Kata does |
|---|---|
| `version`, `requestPermission` | Says version 6; permission is granted, and whether the key is needed |
| `multi` | Runs each action in `actions` |
| `deckNames`, `deckNamesAndIds`, `createDeck` | Decks, with `::` between levels |
| `modelNames`, `modelFieldNames` | `Basic` (Front, Back), `Basic (and reversed card)` (Front, Back), `Cloze` (Text, Back Extra) and `Image Occlusion` (Occlusion, Image, Header, Back Extra, Comments; a picture card, whose Comments aren't kept) |
| `addNote`, `addNotes` | Adds cards; fields arrive as HTML and are converted to Markdown |
| `canAddNotes`, `canAddNotesWithErrorDetail` | Checks each note, duplicates included |
| `findNotes`, `notesInfo` | Kata's search, and each card's fields |
| `updateNoteFields` | Edits a card's fields; a `picture` is refused (store it with `storeMediaFile` first) |
| `getTags`, `addTags`, `removeTags` | Tags |
| `changeDeck` | Moves cards |
| `deleteNotes` | Deletes cards, to Recently deleted |
| `storeMediaFile` | Keeps an image, from `data` (base64) or a full `path`; sounds and videos are accepted and not kept; a `url` is refused, as Kata fetches nothing from the web; a `path` from a listed web page without the key is refused, as a page can't read your disk itself |
| `guiBrowse` | Brings Kata forward showing the card found, or Browse searching the plain words when it finds several |

Duplicates are looked for across the whole library unless `duplicateScope` is `deck`, as in AnkiConnect.

## The `kata` command

```
kata decks                       every deck, with its cards and what's due
kata create-deck <path>          a new deck (`A::B` puts B inside A)
kata find <search> [--limit N] [--after A]
kata card <id>                   one card (its id, or the first 8 characters or more)
kata add <deck> --front T --back T [--extra T] [--tags a,b] [--kind basic|reversed|cloze|typed|picture]
kata add <deck> --file F [--format md|csv|tsv|json]
kata edit <id> [--front T] [--back T] [--extra T] [--tags a,b] [--kind K] [--deck D]
kata import <file> [--add-new-only | --read-again | --replace]
kata mcp                         Kata's MCP server, for an assistant to start
```

- `--json` prints JSON instead of words.
- A value of `-` is read from standard input, for every flag but `--kind` and `--format`.
- It exits with 0 when done, 1 when Kata refused, and 2 when the command line was wrong.

**With Kata open,** the command goes through the local server. If Connections are off, it says "Kata is open with Connections off. Turn them on in Settings › Connections, or quit Kata." and changes nothing. **With Kata closed,** it opens the library itself. If Kata opens while such a command is at work, Kata waits up to 15 seconds for it to finish before opening your cards, and says which happened. The command sends its key only to a server that proves, before each request, that it is Kata's, so a port Kata has left is never sent the key.

## The MCP server

`kata mcp` speaks MCP over standard input and output. It answers both the `initialize` handshake and version 2026-07-28's `server/discover`.

| Tool | What it does |
|---|---|
| `list_decks` | Every deck: its path, id, cards and cards due; a long list a page at a time |
| `find_cards` | Cards matching Kata's search, a page at a time |
| `read_card` | One card in full, by its id |
| `add_cards` | Up to 500 cards to a deck, with the `source` and `passage` they came from |
| `edit_card` | A new front, back, extra or tags for a card |
| `create_deck` | A deck, and any deck above it that's missing |

- **Drafts.** An assistant's cards arrive in Browse's Drafts, and its edits arrive as suggested changes (a later one adds to an earlier one; an edit to a card still in Drafts changes that draft). Each waits there, beside who wrote it and the passage it came from, until you keep or discard it. In Settings › Connections, "Cards from assistants" can let them go straight in instead. Each tool's result says which happened.
- **Results** are at most 20,000 characters. A long card's fields are cut, and the result says so.

### Setting up an assistant

Install the kata command from Settings › Connections first. Then:

**Claude Desktop:** in Settings, Developer, Edit Config, add

```json
{"mcpServers": {"kata": {"command": "/Users/you/.local/bin/kata", "args": ["mcp"]}}}
```

**Claude Code:** in a terminal, run

```
claude mcp add kata -- /Users/you/.local/bin/kata mcp
```

The page shows both with your own path, ready to copy.

## Speed

Measured over a 35,000-card library in a file, through the local server (`cargo test --release -p kata-api --test speed -- --ignored --nocapture`):

| Request | Median |
|---|---|
| Add, read or edit one card | about 6 ms |
| Find a card by its words | about 11 ms |
| AnkiConnect `addNote`, duplicate check across the library included | about 14 ms |
| Yomitan's duplicate check for one note | about 10 ms |
| Add 1,000 cards in one request | about 90 ms |
| `canAddNotes` for 1,000 notes across the library | about 25 ms |

The budgets are 20 ms for a request about one card and 2 s for 1,000 cards in one request.
