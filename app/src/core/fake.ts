// SPDX-License-Identifier: AGPL-3.0-or-later
// Made-up data in the shapes the core gives, for tests, screenshots and
// running the screens in a plain browser. Deterministic: the same options
// give the same library. Lists, search and names follow the core's rules.
import {
  CoreError,
  MAX_PAGE,
  type AppInfo,
  type BrowsePage,
  type BrowseQuery,
  type BrowseRow,
  type CardKind,
  type CardState,
  type CardView,
  type CollectionSummary,
  type CoreApi,
  type DeckSummary,
  type OpenFailure,
} from "./api";
import { nameProblem } from "./names";

export interface FakeOptions {
  /** How many decks. */
  decks?: number;
  /** Cards spread over the decks. */
  cards?: number;
  /** Fail every library command as opening would. */
  failure?: OpenFailure;
  /** Open, but fail every library command as a damaged page would. */
  broken?: boolean;
}

/** A small library for screenshots. */
export const SCREENSHOT: FakeOptions = { decks: 12, cards: 1_240 };
/** A library the size of a large medical deck. */
export const LARGE: FakeOptions = { decks: 40, cards: 35_000 };

const COLLECTIONS = ["Languages", "Medicine", "Programming"];
// Deck i goes in no collection when i % 4 is 3, and otherwise in collection
// i % 3; the names are in an order that puts each in one that fits it.
const NAMES = ["Spanish verbs", "Anatomy", "Rust", "Pharmacology", "Histology", "Algorithms", "Japanese kana", "Microbiology", "TypeScript", "French", "Physiology", "German"];
// Words for made-up fronts and backs; some accented, so search's folding shows.
const WORDS = ["mitochondria", "café", "résumé", "naïve", "verb", "kanji", "borrow", "lifetime", "enzyme", "neuron", "closure", "trait", "ownership", "plural", "accent", "synapse", "vector", "matrix", "tense", "particle", "façade", "über", "protein", "iterator"];
const KINDS: CardKind[] = ["basic", "basic", "reversed", "cloze", "typed", "multiple_choice"];
const ID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const DAY_WINDOW_MS = 36 * 3_600_000;
const MAX_SEARCH_CHARS = 200;
const ROW_CHARS = 200;

type Progress = "new" | "learning" | "mastered";

interface FakeCard {
  id: string;
  deck: string;
  kind: CardKind;
  front: string;
  back: string;
  extra: string;
  progress: Progress;
  due: boolean;
  /** Front, back and extra, folded as search folds them. */
  folded: string;
}

interface FakeDeck {
  id: string;
  name: string;
  collection: string | null;
  reviewedToday: number;
}

/** A stable made-up id for `n` in `space`, spelled as the core spells ids. */
function id(space: number, n: number): string {
  const hex = (space * 1_000_003 + n).toString(16).padStart(12, "0");
  return `00000000-0000-4000-8000-${hex}`;
}

/** Case and accents folded away, as the core's search index does. */
function fold(text: string): string {
  return text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
}

/** The deck order the core uses: name with ASCII case folded, then id. */
function deckKey(deck: FakeDeck): string {
  return `${deck.name.replace(/[A-Z]/g, (c) => c.toLowerCase())}\u0000${deck.id}`;
}

function compare(a: string, b: string): number {
  return a < b ? -1 : a > b ? 1 : 0;
}

/** The first non-empty line, trimmed and cut short, as a row shows it. */
function firstLine(front: string): string {
  const line = front.split("\n").find((l) => l.trim() !== "") ?? "";
  return [...line.trim()].slice(0, ROW_CHARS).join("");
}

function escapeHtml(text: string): string {
  return text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}

function html(text: string): string {
  return text === "" ? "" : `<p>${escapeHtml(text).replace(/\n/g, "<br>")}</p>`;
}

function made(n: number, deck: string, deckName: string): FakeCard {
  const word = (k: number) => WORDS[(n * 7 + k * 13) % WORDS.length] ?? "word";
  const front = `What does ${word(0)} mean in ${deckName}? (${String(n + 1)})\nThink of ${word(1)} first.`;
  const back = `It is the ${word(2)} of the ${word(3)}.`;
  const extra = n % 3 === 0 ? `See also ${word(4)}.` : "";
  // Sevenths: three never reviewed, two learning, two mastered; a third of
  // the reviewed ones are due.
  const progress: Progress = n % 7 < 3 ? "new" : n % 7 < 5 ? "learning" : "mastered";
  return {
    id: id(3, n),
    deck,
    kind: KINDS[n % KINDS.length] ?? "basic",
    front,
    back,
    extra,
    progress,
    due: progress !== "new" && n % 3 === 0,
    folded: fold(`${front}\n${back}\n${extra}`),
  };
}

/** A list position: the deck key and card id of the last row given. */
function encodeCursor(deck: FakeDeck, card: string): string {
  return `${encodeURIComponent(deckKey(deck))}~${card}`;
}

function decodeCursor(text: string): { deck: string; card: string } | null {
  const at = text.lastIndexOf("~");
  const card = text.slice(at + 1);
  if (at < 0 || !ID.test(card)) {
    return null;
  }
  try {
    return { deck: decodeURIComponent(text.slice(0, at)), card };
  } catch {
    return null;
  }
}

function badInput(message: string): CoreError {
  return new CoreError({ kind: "badInput", message });
}

/** `text` as an id, or a `badId` error. */
function parsedId(text: string): string {
  if (!ID.test(text)) {
    throw new CoreError({ kind: "badId", id: [...text].slice(0, 64).join("") });
  }
  return text;
}

/** `text` trimmed, or a `badName` error. */
function checkedName(text: string): string {
  const problem = nameProblem(text);
  if (problem) {
    throw new CoreError({ kind: "badName", reason: problem });
  }
  return text.trim();
}

export class FakeCore implements CoreApi {
  readonly #decks: FakeDeck[] = [];
  readonly #collections: CollectionSummary[];
  /** Each deck's cards in list order (by id). */
  readonly #cards = new Map<string, FakeCard[]>();
  readonly #cardsById = new Map<string, FakeCard>();
  readonly #failure: OpenFailure | undefined;
  readonly #broken: boolean;
  #made = 0;

  constructor(options: FakeOptions = SCREENSHOT) {
    const decks = options.decks ?? 0;
    const cards = options.cards ?? 0;
    this.#failure = options.failure;
    this.#broken = options.broken ?? false;
    this.#collections = COLLECTIONS.map((name, i) => ({ id: id(1, i), name }));
    let n = 0;
    for (let i = 0; i < decks; i += 1) {
      const total = Math.floor(cards / decks) + (i < cards % decks ? 1 : 0);
      const name = NAMES[i % NAMES.length] ?? "Deck";
      const deck: FakeDeck = {
        id: id(2, i),
        name: i < NAMES.length ? name : `${name} ${String(Math.floor(i / NAMES.length) + 1)}`,
        collection: i % 4 === 3 ? null : (this.#collections[i % COLLECTIONS.length]?.id ?? null),
        reviewedToday: Math.floor(total / 9),
      };
      const list: FakeCard[] = [];
      for (let k = 0; k < total; k += 1, n += 1) {
        const card = made(n, deck.id, deck.name);
        list.push(card);
        this.#cardsById.set(card.id, card);
      }
      this.#decks.push(deck);
      this.#cards.set(deck.id, list);
    }
    this.#sortDecks();
  }

  appInfo(): Promise<AppInfo> {
    return Promise.resolve({ version: "0.1.0", renderVersion: 2, schemaVersion: 4 });
  }

  decks(dayStart: number): Promise<DeckSummary[]> {
    return this.#answer(() => {
      if (!(Math.abs(dayStart - Date.now()) <= DAY_WINDOW_MS)) {
        throw badInput(`the day can't start at ${String(dayStart)}`);
      }
      return this.#decks.map((d) => this.#summary(d));
    });
  }

  collections(): Promise<CollectionSummary[]> {
    return this.#answer(() => this.#collections.map((c) => ({ ...c })));
  }

  browse(query: BrowseQuery, after: string | null, limit: number): Promise<BrowsePage> {
    return this.#answer(() => {
      if (!Number.isInteger(limit) || limit < 1 || limit > MAX_PAGE) {
        throw badInput(`a page holds 1 to ${String(MAX_PAGE)} rows`);
      }
      if ([...query.text].length > MAX_SEARCH_CHARS) {
        throw badInput("the search text is too long");
      }
      const deck = query.deck === null ? null : parsedId(query.deck);
      const cursor = after === null ? null : decodeCursor(after);
      if (after !== null && cursor === null) {
        throw badInput("that list position is not one a page gave");
      }
      const words = fold(query.text)
        .split(/\s+/)
        .filter((w) => w !== "");
      const matches = (card: FakeCard): boolean =>
        (query.state === null || this.#state(card) === query.state) && words.every((w) => card.folded.includes(w));
      const rows: BrowseRow[] = [];
      let total = 0;
      let more = false;
      for (const d of this.#decks) {
        if (deck !== null && d.id !== deck) {
          continue;
        }
        const key = deckKey(d);
        for (const card of this.#cards.get(d.id) ?? []) {
          if (!matches(card)) {
            continue;
          }
          total += 1;
          const past = cursor === null || key > cursor.deck || (key === cursor.deck && card.id > cursor.card);
          if (!past) {
            continue;
          }
          if (rows.length < limit) {
            rows.push({ id: card.id, deck: card.deck, kind: card.kind, front: firstLine(card.front), state: this.#state(card) });
          } else {
            more = true;
          }
        }
      }
      const last = rows.at(-1);
      const lastDeck = this.#decks.find((d) => d.id === last?.deck);
      return {
        total: after === null ? total : null,
        rows,
        next: more && last && lastDeck ? encodeCursor(lastDeck, last.id) : null,
      };
    });
  }

  card(cardId: string): Promise<CardView | null> {
    return this.#answer(() => {
      const card = this.#cardsById.get(parsedId(cardId));
      if (!card) {
        return null;
      }
      return {
        id: card.id,
        deck: card.deck,
        kind: card.kind,
        frontHtml: html(card.front),
        backHtml: html(card.back),
        extraHtml: html(card.extra),
        state: this.#state(card),
      };
    });
  }

  createDeck(name: string, collection: string | null): Promise<string> {
    return this.#answer(() => {
      const checked = checkedName(name);
      const into = collection === null ? null : this.#liveCollection(collection);
      this.#made += 1;
      const deck: FakeDeck = { id: id(4, this.#made), name: checked, collection: into, reviewedToday: 0 };
      this.#decks.push(deck);
      this.#cards.set(deck.id, []);
      this.#sortDecks();
      return deck.id;
    });
  }

  createCollection(name: string): Promise<string> {
    return this.#answer(() => {
      const checked = checkedName(name);
      this.#made += 1;
      const collection = { id: id(5, this.#made), name: checked };
      this.#collections.push(collection);
      this.#collections.sort((a, b) => compare(a.name, b.name) || compare(a.id, b.id));
      return collection.id;
    });
  }

  renameDeck(deckId: string, name: string): Promise<void> {
    return this.#answer(() => {
      const deck = this.#liveDeck(deckId);
      deck.name = checkedName(name);
      this.#sortDecks();
    });
  }

  moveDeck(deckId: string, collection: string | null): Promise<void> {
    return this.#answer(() => {
      const deck = this.#liveDeck(deckId);
      deck.collection = collection === null ? null : this.#liveCollection(collection);
    });
  }

  launched(): Promise<void> {
    return Promise.resolve();
  }

  #state(card: FakeCard): CardState {
    return card.due ? "due" : card.progress;
  }

  #summary(deck: FakeDeck): DeckSummary {
    const cards = this.#cards.get(deck.id) ?? [];
    const count = (keep: (c: FakeCard) => boolean) => cards.filter(keep).length;
    return {
      id: deck.id,
      name: deck.name,
      collection: deck.collection,
      due: count((c) => c.due),
      new: count((c) => c.progress === "new"),
      total: cards.length,
      mastered: count((c) => c.progress === "mastered"),
      learning: count((c) => c.progress === "learning"),
      unreviewed: count((c) => c.progress === "new"),
      reviewedToday: deck.reviewedToday,
    };
  }

  #sortDecks(): void {
    this.#decks.sort((a, b) => compare(deckKey(a), deckKey(b)));
  }

  #liveDeck(text: string): FakeDeck {
    const wanted = parsedId(text);
    const deck = this.#decks.find((d) => d.id === wanted);
    if (!deck) {
      throw new CoreError({ kind: "failed", message: "no such deck" });
    }
    return deck;
  }

  #liveCollection(text: string): string {
    const wanted = parsedId(text);
    const collection = this.#collections.find((c) => c.id === wanted);
    if (!collection) {
      throw new CoreError({ kind: "failed", message: "no such collection" });
    }
    return collection.id;
  }

  /** Answer as the core would: failing as opening failed, or with `make`'s value or error. */
  #answer<T>(make: () => T): Promise<T> {
    if (this.#failure) {
      return Promise.reject(new CoreError({ kind: "openFailed", reason: this.#failure, folder: "/Users/someone/Library/Application Support/au.ben-dev.kata" }));
    }
    if (this.#broken) {
      return Promise.reject(new CoreError({ kind: "failed", message: "database disk image is malformed" }));
    }
    try {
      return Promise.resolve(make());
    } catch (error) {
      return Promise.reject(error instanceof Error ? error : new Error(String(error)));
    }
  }
}
