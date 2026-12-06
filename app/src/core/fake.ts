// SPDX-License-Identifier: AGPL-3.0-or-later
// Made-up data in the shapes the core gives, for tests, screenshots and
// running the screens in a plain browser. Deterministic: the same options
// give the same library.
import { CoreError, type AppInfo, type CollectionSummary, type CoreApi, type DeckSummary, type OpenFailure } from "./api";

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

/** A stable made-up id for `n` in `space`, spelled as the core spells ids. */
function id(space: number, n: number): string {
  const hex = (space * 1_000_003 + n).toString(16).padStart(12, "0");
  return `00000000-0000-4000-8000-${hex}`;
}

export class FakeCore implements CoreApi {
  readonly #decks: DeckSummary[];
  readonly #collections: CollectionSummary[];
  readonly #failure: OpenFailure | undefined;
  readonly #broken: boolean;

  constructor(options: FakeOptions = SCREENSHOT) {
    const decks = options.decks ?? 0;
    const cards = options.cards ?? 0;
    this.#failure = options.failure;
    this.#broken = options.broken ?? false;
    this.#collections = COLLECTIONS.map((name, i) => ({ id: id(1, i), name }));
    this.#decks = Array.from({ length: decks }, (_, i) => {
      const total = Math.floor(cards / decks) + (i < cards % decks ? 1 : 0);
      const name = NAMES[i % NAMES.length] ?? "Deck";
      return {
        id: id(2, i),
        name: i < NAMES.length ? name : `${name} ${Math.floor(i / NAMES.length) + 1}`,
        collection: i % 4 === 3 ? null : (this.#collections[i % COLLECTIONS.length]?.id ?? null),
        due: Math.floor(total / (3 + (i % 5))),
        new: Math.floor(total / (7 + (i % 3))),
        total,
      };
    }).sort((a, b) => a.name.localeCompare(b.name) || a.id.localeCompare(b.id));
  }

  appInfo(): Promise<AppInfo> {
    return Promise.resolve({ version: "0.1.0", renderVersion: 2, schemaVersion: 3 });
  }

  decks(): Promise<DeckSummary[]> {
    return this.#answer(() => this.#decks.map((d) => ({ ...d })));
  }

  collections(): Promise<CollectionSummary[]> {
    return this.#answer(() => this.#collections.map((c) => ({ ...c })));
  }

  launched(): Promise<void> {
    return Promise.resolve();
  }

  #answer<T>(make: () => T): Promise<T> {
    if (this.#failure) {
      return Promise.reject(new CoreError({ kind: "openFailed", reason: this.#failure, folder: "/Users/someone/Library/Application Support/au.ben-dev.kata" }));
    }
    if (this.#broken) {
      return Promise.reject(new CoreError({ kind: "failed", message: "database disk image is malformed" }));
    }
    return Promise.resolve(make());
  }
}
