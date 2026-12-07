// SPDX-License-Identifier: AGPL-3.0-or-later
// The one interface the screens talk to. `TauriCore` calls the app's
// commands; `FakeCore` answers with made-up data for tests and screenshots.

export interface AppInfo {
  version: string;
  renderVersion: number;
  schemaVersion: number;
}

export interface DeckSummary {
  id: string;
  name: string;
  /** `null` when the deck is in no collection. */
  collection: string | null;
  /** Prompts due now that can be studied; new prompts count in `new`, not here. */
  due: number;
  /** Cards with a prompt due now, as Browse's due filter counts them. */
  dueCards: number;
  new: number;
  /** Cards, suspended ones included. */
  total: number;
  /** Cards not suspended, by how far along they are: each is one of these. */
  mastered: number;
  learning: number;
  unreviewed: number;
  /** Reviews since the day began. */
  reviewedToday: number;
}

/** Where a card stands. Due wins: a mastered card that is due is due. */
export type CardState = "new" | "learning" | "mastered" | "due";

export type CardKind = "basic" | "reversed" | "cloze" | "typed" | "multiple_choice";

/** What a list shows: cards holding every word of `text` (case and accents ignored), in `state`, in `deck`. */
export interface BrowseQuery {
  text: string;
  state: CardState | null;
  deck: string | null;
}

export interface BrowseRow {
  id: string;
  deck: string;
  kind: CardKind;
  /** The first non-empty line of the front as typed, at most 200 characters. Show as text, never as HTML. */
  front: string;
  state: CardState;
}

export interface BrowsePage {
  /** How many cards match, on the first page only (`null` after). */
  total: number | null;
  rows: BrowseRow[];
  /** Pass back for the next page; `null` on the last. */
  next: string | null;
}

/** A card to show, its fields as safe HTML. */
export interface CardView {
  id: string;
  deck: string;
  kind: CardKind;
  frontHtml: string;
  backHtml: string;
  extraHtml: string;
  state: CardState;
}

/** The most rows a page may hold. */
export const MAX_PAGE = 500;

/** Longest name for a deck or collection, in characters. */
export const MAX_NAME = 120;

/** The most characters of search text the core takes. */
export const MAX_SEARCH = 200;

/** Why a name was refused. */
export type NameProblem = "empty" | "long" | "control";

export interface CollectionSummary {
  id: string;
  name: string;
}

/** Why the library couldn't be opened or read; `unknown` for any other failure. */
export type OpenFailure = "newer" | "locked" | "damaged" | "disk" | "unknown";

/** Why a command couldn't answer, as the core says it. */
export type CoreErrorDetail =
  | { kind: "openFailed"; reason: OpenFailure; folder: string }
  | { kind: "badId"; id: string }
  | { kind: "badName"; reason: NameProblem }
  | { kind: "badInput"; message: string }
  | { kind: "failed"; message: string };

export class CoreError extends Error {
  readonly detail: CoreErrorDetail;

  constructor(detail: CoreErrorDetail) {
    super(detail.kind);
    this.name = "CoreError";
    this.detail = detail;
  }
}

export interface CoreApi {
  appInfo(): Promise<AppInfo>;
  /** Every deck with its counts; `dayStart` (ms) is the start of the user's day, within 36 hours of now. */
  decks(dayStart: number): Promise<DeckSummary[]>;
  collections(): Promise<CollectionSummary[]>;
  /** A page of the cards `query` matches, after `after` (a page's `next`), `limit` rows at most (1 to 500). */
  browse(query: BrowseQuery, after: string | null, limit: number): Promise<BrowsePage>;
  /**
   * The page of the same list starting at row `index` (0 is the top), with the count. Costs about a count:
   * for a jump, or reading a list again after the library changed; scrolling on uses `browse` with `next`.
   */
  browseAt(query: BrowseQuery, index: number, limit: number): Promise<BrowsePage>;
  /** The card, or `null` when it is missing or deleted. */
  card(id: string): Promise<CardView | null>;
  /** Make a deck; its id. Names are trimmed and checked. */
  createDeck(name: string, collection: string | null): Promise<string>;
  /** Make a collection; its id. */
  createCollection(name: string): Promise<string>;
  renameDeck(id: string, name: string): Promise<void>;
  /** Put the deck in `collection`, or in none. */
  moveDeck(id: string, collection: string | null): Promise<void>;
  /** Tell the core the first screen has painted, for launch timing. Only the first call counts. */
  launched(): Promise<void>;
}
