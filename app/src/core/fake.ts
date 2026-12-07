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
import { nameProblem, trimmedName } from "./names";

/** One deck drawn exactly: its cards are the first `due` due, then `mastered` mastered, then new. */
export interface DeckSpec {
  name: string;
  /** Index into the collections, or `null` for none. */
  collection: number | null;
  cards: number;
  due: number;
  mastered: number;
  reviewedToday: number;
}

export interface FakeOptions {
  /** How many decks. */
  decks?: number;
  /** Cards spread over the decks. */
  cards?: number;
  /** Collection names, in place of the usual three. */
  collections?: string[];
  /** Decks drawn exactly, in place of `decks` and `cards`. */
  specs?: DeckSpec[];
  /** Fail every library command as opening would. */
  failure?: OpenFailure;
  /** Open, but fail every library command as a damaged page would. */
  broken?: boolean;
}

/** A small library for screenshots. */
export const SCREENSHOT: FakeOptions = { decks: 12, cards: 1_240 };
/** A library the size of a large medical deck. */
export const LARGE: FakeOptions = { decks: 40, cards: 35_000 };

const spec = (name: string, collection: number | null, cards: number, due: number, mastered: number, reviewedToday = 0): DeckSpec => ({
  name,
  collection,
  cards,
  due,
  mastered,
  reviewedToday,
});

/** Libraries for showing each state of the screens, by name (`?library=` in a plain browser). */
export const PRESETS: Readonly<Record<string, FakeOptions>> = {
  large: LARGE,
  empty: { specs: [] },
  /** Nothing due; one deck reviewed today, one empty, one collection with no decks. */
  resting: {
    collections: ["Languages", "Medicine", "Music", "Programming"],
    specs: [
      spec("Spanish verbs", 0, 60, 0, 60),
      spec("Anatomy", 1, 120, 0, 80, 14),
      spec("Rust", 3, 0, 0, 0),
      spec("Trivia", null, 30, 0, 12),
    ],
  },
  /** Stacks for 0, 1, 5, 9 and 40 due. */
  stacks: {
    specs: [spec("None due", 0, 50, 0, 5), spec("One due", 0, 50, 1, 5), spec("Five due", 1, 50, 5, 5), spec("Nine due", 2, 50, 9, 5), spec("Forty due", null, 50, 40, 5)],
  },
  /** 500 decks in 100 collections, a library at its widest. */
  wide: { decks: 500, cards: 5_000, collections: Array.from({ length: 100 }, (_, i) => `Subject ${String(i + 1)}`) },
  /** One deck of 35,000 cards, the size of a large medical deck. */
  huge: { specs: [spec("Everything", 1, 35_000, 2_900, 9_000)] },
  /** Names at the edges: the longest the app writes, one far longer from elsewhere, right to left. */
  names: {
    collections: [`${"Pathology and pharmacology of the cardiovascular system ".repeat(2).trim()}`, "עברית"],
    specs: [
      spec("Physiology ".repeat(11).trim().slice(0, 120), 0, 40, 12, 4),
      spec("Antidote".repeat(1_250), 0, 10, 2, 1),
      spec("עברית למתחילים: פעלים בבניין פיעל", 1, 30, 7, 3),
      spec("Supercalifragilisticexpialidocious".repeat(3), null, 5, 0, 5, 2),
    ],
  },
};

const COLLECTIONS = ["Languages", "Medicine", "Programming"];
// Deck i goes in no collection when i % 4 is 3, and otherwise in collection
// i % 3; the names are in an order that puts each in one that fits it.
const NAMES = ["Spanish verbs", "Anatomy", "Rust", "Pharmacology", "Histology", "Algorithms", "Japanese kana", "Microbiology", "TypeScript", "French", "Physiology", "German"];
// Words for made-up fronts and backs; some accented, so search's folding shows.
const WORDS = ["mitochondria", "café", "résumé", "naïve", "verb", "kanji", "borrow", "lifetime", "enzyme", "neuron", "closure", "trait", "ownership", "plural", "accent", "synapse", "vector", "matrix", "tense", "particle", "façade", "über", "protein", "iterator"];
const KINDS: CardKind[] = ["basic", "basic", "cloze", "reversed", "typed", "multiple_choice"];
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

/** Where the first card with an id after `id` sits in `cards` (in id order). */
function firstAfter(cards: readonly FakeCard[], id: string): number {
  let low = 0;
  let high = cards.length;
  while (low < high) {
    const middle = (low + high) >>> 1;
    if ((cards[middle]?.id ?? "") <= id) {
      low = middle + 1;
    } else {
      high = middle;
    }
  }
  return low;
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
  return trimmedName(text);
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
    this.#collections = (options.collections ?? COLLECTIONS).map((name, i) => ({ id: id(1, i), name }));
    if (options.specs) {
      this.#drawn(options.specs);
      return;
    }
    let n = 0;
    for (let i = 0; i < decks; i += 1) {
      const total = Math.floor(cards / decks) + (i < cards % decks ? 1 : 0);
      const name = NAMES[i % NAMES.length] ?? "Deck";
      const deck: FakeDeck = {
        id: id(2, i),
        name: i < NAMES.length ? name : `${name} ${String(Math.floor(i / NAMES.length) + 1)}`,
        collection: i % 4 === 3 ? null : (this.#collections[i % this.#collections.length]?.id ?? null),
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

  /** Decks made exactly as `specs` say. */
  #drawn(specs: readonly DeckSpec[]): void {
    let n = 0;
    specs.forEach((s, i) => {
      const deck: FakeDeck = {
        id: id(2, i),
        name: s.name,
        collection: s.collection === null ? null : (this.#collections[s.collection]?.id ?? null),
        reviewedToday: s.reviewedToday,
      };
      const list: FakeCard[] = [];
      for (let k = 0; k < s.cards; k += 1, n += 1) {
        const progress: Progress = k < s.due ? "learning" : k < s.due + s.mastered ? "mastered" : "new";
        const card = { ...made(n, deck.id, deck.name), progress, due: k < s.due };
        list.push(card);
        this.#cardsById.set(card.id, card);
      }
      this.#decks.push(deck);
      this.#cards.set(deck.id, list);
    });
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
    return this.#answer(() => this.#page(query, after, 0, limit));
  }

  browseAt(query: BrowseQuery, index: number, limit: number): Promise<BrowsePage> {
    return this.#answer(() => {
      if (!Number.isInteger(index) || index < 0 || index > 0xffff_ffff) {
        throw badInput("a row number is a whole number from 0");
      }
      return this.#page(query, null, index, limit);
    });
  }

  /** Rows after `after` (or from the top), skipping `skip` of them first. */
  #page(query: BrowseQuery, after: string | null, skip: number, limit: number): BrowsePage {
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
    // The first page counts every match; later ones seek to the cursor and stop at the page's end.
    decks: for (const d of this.#decks) {
      const key = deckKey(d);
      if ((deck !== null && d.id !== deck) || (cursor !== null && key < cursor.deck)) {
        continue;
      }
      const list = this.#cards.get(d.id) ?? [];
      const start = cursor !== null && key === cursor.deck ? firstAfter(list, cursor.card) : 0;
      for (let i = start; i < list.length; i += 1) {
        const card = list[i];
        if (!card || !matches(card)) {
          continue;
        }
        total += 1;
        if (total <= skip) {
          continue;
        }
        if (rows.length < limit) {
          rows.push({ id: card.id, deck: card.deck, kind: card.kind, front: firstLine(card.front), state: this.#state(card) });
        } else {
          more = true;
          if (cursor !== null) {
            break decks;
          }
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

  /** For tests: a deck's id by its name. */
  deckNamed(name: string): string | undefined {
    return this.#decks.find((d) => d.name === name)?.id;
  }

  /** For tests: delete a deck and its cards, as another device would. */
  deleteDeck(deckId: string): void {
    const at = this.#decks.findIndex((d) => d.id === deckId);
    if (at < 0) {
      return;
    }
    this.#decks.splice(at, 1);
    for (const card of this.#cards.get(deckId) ?? []) {
      this.#cardsById.delete(card.id);
    }
    this.#cards.delete(deckId);
  }

  #state(card: FakeCard): CardState {
    return card.due ? "due" : card.progress;
  }

  #summary(deck: FakeDeck): DeckSummary {
    const cards = this.#cards.get(deck.id) ?? [];
    const count = (keep: (c: FakeCard) => boolean) => cards.filter(keep).length;
    // A reversed card asks two prompts, front and back; the rest ask one.
    const prompts = (keep: (c: FakeCard) => boolean) => cards.reduce((sum, c) => sum + (keep(c) ? (c.kind === "reversed" ? 2 : 1) : 0), 0);
    return {
      id: deck.id,
      name: deck.name,
      collection: deck.collection,
      due: prompts((c) => c.due),
      dueCards: count((c) => c.due),
      new: prompts((c) => c.progress === "new"),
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
