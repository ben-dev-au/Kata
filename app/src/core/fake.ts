// SPDX-License-Identifier: AGPL-3.0-or-later
// Made-up data in the shapes the core gives, for tests, screenshots and
// running the screens in a plain browser. Deterministic: the same options
// give the same library. Lists, search, names and study follow the core's
// rules; schedules are simpler (a fixed interval for each grade).
import {
  CoreError,
  DEMO_CAPABILITIES,
  EVERY_CAPABILITY,
  type Capabilities,
  MAX_EDITOR_LABEL,
  MAX_PAGE,
  MAX_TYPED,
  type SyncStatus,
  type SyncState,
  type RewindDone,
  type RewindPreview,
  type RewindProgress,
  type RewindReport,
  type UnusedImages,
  type BackupInfo,
  type LibraryInfo,
  type RestoredLibrary,
  type Accents,
  type AppInfo,
  type Archived,
  type DeleteCounts,
  type Deleted,
  type EntityRef,
  type BrowsePage,
  type BrowseQuery,
  type BrowseRow,
  type Connections,
  type DraftCard,
  type DraftCounts,
  type DraftNote,
  type Installed,
  type KeepCounts,
  type Suggestion,
  type CardEdit,
  type CardInput,
  type CardPreview,
  type RustfmtOutcome,
  type CardKind,
  type CardSort,
  type CardState,
  type CardView,
  type CollectionSummary,
  type CoreApi,
  type ImportId,
  type CardAs,
  type CardRow,
  type RowTag,
  type ImportPlan,
  type ImportNotes,
  type NotesOf,
  type ImportRun,
  type IntoCollection,
  type PlanOptions,
  type Day,
  type DeckList,
  type NextDue,
  type DeckSummary,
  type EditableCard,
  type EditOutcome,
  type Grade,
  type OpenFailure,
  type OpeningNotice,
  type PromptRef,
  type Queued,
  type SettledEdit,
  type Unsaved,
  type WriteState,
  type Scope,
  type StudyMode,
  type StudyPage,
  type StudyPrompt,
  type StudyQuery,
  type Today,
  type TypedVerdict,
  type Stats,
  type Workload,
} from "./api";
import { pictureNumbers, readPicture } from "../card/picture";
import { clozeNumbers } from "../editor/cloze";
import { answerOf, typedMatches } from "./fake-answers";
import { checkCard, checkEdit, checkLanguage, mediaPath, metBy, parsedSeen, seenOf, STAMPED, UNCHANGED, type Changes } from "./fake-editing";
import { compare, fold, sortKey } from "./fake-fold";
import { listedFront } from "./fake-fronts";
import { pictureHtml, pictureWords } from "./fake-picture";
import { eachTagOnce, passes, readRowPosition, rowPosition, sorted, type Listed } from "./fake-lists";
import { inheritedDates, recent, sameThing, subtree, type Binned } from "./fake-organise";
import { compareKeys, placeDecks, type Place } from "./fake-tree";
import { FakeWrites, type KeptWrite } from "./fake-writes";
import { FakeImports } from "./fake-import";
import { FakeRewinds, previewOf, type Counted, type FakePoint } from "./fake-rewind";
import { syncLine } from "./fake-sync";
import { FakeLibraries } from "./fake-libraries";
import { cardPrompts, studyPage, type Schedule, type StudySource } from "./fake-study";
import { INTERVAL_MS } from "./fake-catching-up";
import { statsOf, type StatsPrompt } from "./fake-stats";
import { answerTimes, holidayEnd, offer, todayPage, type TodaySource } from "./fake-today";
import { normalisedSetting, workloadOf } from "./fake-workload";
import { counted, dayIn, isZone, type ZonedDay } from "./zoned";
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
  /** What the build can do; every capability unless given. */
  capabilities?: Capabilities;
  /** A new install: nothing chosen for sync, so the first launch asks where the cards live. */
  firstLaunch?: boolean;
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
  /**
   * Writes the last made-up library kept on quitting anyway: written first,
   * in order, as the core writes its file on opening; or a file of them that
   * can't be read, set aside.
   */
  unsaved?: readonly KeptWrite[] | "unreadable";
  /** Open with saving failing, as a library another program holds: what was kept can't be written yet. */
  writesFail?: boolean;
  /** Cards another device changed since the last made-up library closed, by id: their front now. */
  changedElsewhere?: Readonly<Record<string, string>>;
  /** Cards or decks another device deleted since the last made-up library closed. */
  deletedElsewhere?: readonly string[];
}

/** The made-up library's folder, as the core would name the app's data folder. */
const FOLDER = "/Users/someone/Library/Application Support/au.ben-dev.kata";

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
  /** A new install, before anything is chosen or made. */
  new: { specs: [], collections: [], firstLaunch: true },
  /** Nothing to study (nothing due, no new cards); one deck reviewed today, one empty, one collection with no decks. */
  resting: {
    collections: ["Languages", "Medicine", "Music", "Programming"],
    specs: [
      spec("Spanish verbs", 0, 60, 0, 60),
      spec("Anatomy", 1, 120, 0, 120, 14),
      spec("Rust", 3, 0, 0, 0),
      spec("Trivia", null, 30, 0, 30),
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
  /** Edits kept from quitting anyway, each to a card deleted since: more for opening to say than the screen holds. */
  "kept-aside": {
    specs: [spec("Spanish verbs", null, 10, 2, 0)],
    unsaved: Array.from({ length: 24 }, (_, i): KeptWrite => ({ batch: `kept-${String(i)}`, kind: "edit", card: id(9, i), seen: seenOf(UNCHANGED), edit: { front: `Gone ${String(i)}` } })),
  },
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
/** Tags for one made-up card in five. */
const TAGS = ["exam", "chapter::1", "chapter::2", "tricky"];
const KINDS: CardKind[] = ["basic", "basic", "cloze", "reversed", "typed", "multiple_choice"];
const ID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const KEY = /^(front|back|c[1-9]\d*)$/;
const HOUR_MS = 3_600_000;
const DAY_MS = 24 * HOUR_MS;
const MASTERED_MS = 21 * DAY_MS;
const DAY_WINDOW_MS = 36 * 3_600_000;
const MAX_SEARCH_CHARS = 200;
const ROW_CHARS = 200;

type Progress = "new" | "learning" | "mastered";

interface PromptSchedule extends Schedule {
  reps: number;
  /** Its last interval reached mastery; a card is mastered when every prompt it asks is. */
  strong: boolean;
  /** Times it was learnt and then got wrong; none when left out. */
  lapses?: number;
}

/** Whether a prompt of `card` was never reviewed. */
function hasNew(card: { prompts: ReadonlyMap<string, Schedule> }): boolean {
  for (const s of card.prompts.values()) {
    if (s.due === null) {
      return true;
    }
  }
  return false;
}

interface FakeCard {
  id: string;
  deck: string;
  kind: CardKind;
  front: string;
  back: string;
  extra: string;
  /** A multiple-choice card's own wrong options. */
  choices: string[];
  /** The change that last set each field a stamp covers: an edit read before it isn't saved over it. */
  changed: Changes;
  /** How far along once reviewed; a card with no prompt reviewed is new whatever this says. */
  progress: Progress;
  /** Each prompt the card asks, in card order. */
  prompts: Map<string, PromptSchedule>;
  /** Front, back and extra, folded as search folds them. */
  folded: string;
  /** Set aside: never studied, and left out of every count but the deck's total. */
  suspended?: boolean;
  /** Nice to learn by its own mark. */
  nice?: boolean;
  /** When it was made (ms). */
  added: number;
  /** When it last changed (ms), when that is after it was made. */
  edited?: number;
  /** Who wrote it, while it is a draft: drafts wait in their own map until kept. */
  draft?: DraftNote;
  /** An assistant's change waiting beside it. */
  suggestion?: Suggestion;
  /** Its tags, where it has some. */
  tags?: string[];
  /** The progress of questions it no longer asks, which comes back with them. */
  rested?: Map<string, PromptSchedule>;
}

/** One answer the fake recorded, with what it replaced, so it can be undone. */
interface FakeReview {
  card: string;
  deck: string;
  key: string;
  at: number;
  grade: Grade;
  mode: StudyMode;
  durationMs: number;
  before: PromptSchedule;
  live: boolean;
}

interface FakeDeck {
  id: string;
  name: string;
  collection: string | null;
  reviewedToday: number;
  codeLanguage: string;
  /** Assessment dates, `YYYY-MM-DD`, sorted and each once. */
  assessments: string[];
  nice: boolean;
  /** The deck it sits inside, as written (decision 112). */
  parent: string | null;
  archived: boolean;
  /** When its parent was last set, so a loop is cut at the deck moved last. */
  parentSet: number;
  /** When one of its own fields last changed (ms); 0 for never since it was made. */
  edited?: number;
}

/** A stable made-up id for `n` in `space`, spelled as the core spells ids. */
function id(space: number, n: number): string {
  const hex = (space * 1_000_003 + n).toString(16).padStart(12, "0");
  return `00000000-0000-4000-8000-${hex}`;
}

/** The first non-empty line, trimmed and cut short, as a row shows it. */
function firstLine(front: string): string {
  const line = front.split("\n").find((l) => l.trim() !== "") ?? "";
  return [...line.trim()].slice(0, ROW_CHARS).join("");
}

function escapeHtml(text: string): string {
  return text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}

/** A field as HTML; each cloze a span the review screen hides by number, and each image of the library's own an `img`, as the core marks them. */
function html(text: string): string {
  const marked = escapeHtml(text)
    .replace(/!\[([^\]\n]*)\]\((media\/[0-9a-f]{64}\.(?:png|jpg|gif|webp|svg))\)/g, '<img src="$2" alt="$1">')
    .replace(/\[([^\]\n]*)\]\((media\/[0-9a-f]{64}\.txt)\)/g, '<a href="$2">$1</a>')
    .replace(/\{\{c([1-9]\d*)::(.*?)(?:::(.*?))?\}\}/gs, (_, n: string, answer: string, hint?: string) => {
    const hinted = hint === undefined ? "" : ` data-hint="${hint}"`;
    return `<span class="kata-cloze" data-cloze="${n}" data-first=""${hinted}>${answer}</span>`;
  });
  return text === "" ? "" : `<p>${marked.replace(/\n/g, "<br>")}</p>`;
}

/** A card's fields as HTML: a picture card's front with its boxes over its picture. */
function fieldsHtml(card: Pick<FakeCard, "kind" | "front" | "back" | "extra">): { frontHtml: string; backHtml: string; extraHtml: string } {
  const frontHtml = card.kind === "picture" ? pictureHtml(card.front, html, escapeHtml) : html(card.front);
  return { frontHtml, backHtml: html(card.back), extraHtml: html(card.extra) };
}

/** What a search reads of a card. */
function searched(card: Pick<FakeCard, "kind" | "front" | "back" | "extra">): string {
  return fold(`${card.kind === "picture" ? pictureWords(card.front) : card.front}\n${card.back}\n${card.extra}`);
}

/** The prompts a card asks, in card order. */
function keysOf(kind: CardKind, front: string): string[] {
  if (kind === "reversed") {
    return ["front", "back"];
  }
  const asked = kind === "cloze" ? clozeNumbers(front) : kind === "picture" ? pictureNumbers(front) : null;
  return asked?.map((n) => `c${String(n)}`) ?? ["front"];
}

/** Each prompt's schedule, as of `born`, for a card `progress` along and due or not; `n` spreads the times. */
function schedules(kind: CardKind, front: string, progress: Progress, due: boolean, n: number, born: number): Map<string, PromptSchedule> {
  const map = new Map<string, PromptSchedule>();
  for (const key of keysOf(kind, front)) {
    if (progress === "new") {
      map.set(key, { due: null, last: null, reps: 0, strong: false });
    } else if (due) {
      const at = born - ((n % 48) + 1) * HOUR_MS;
      // A mastered card that is due has been reviewed as often as any mastered card.
      map.set(key, { due: at, last: at - 2 * DAY_MS, reps: progress === "mastered" ? 6 : 2, strong: progress === "mastered" });
    } else {
      const days = ((n % 30) + 1) * DAY_MS;
      map.set(key, { due: born + days, last: born - days, reps: progress === "mastered" ? 6 : 2, strong: progress === "mastered" });
    }
  }
  return map;
}

/** Card `n`, made as of `born`: `drawn` sets how far along it is, or its number does. */
function made(n: number, deck: string, deckName: string, born: number, drawn?: { progress: Progress; due: boolean }): FakeCard {
  const word = (k: number) => WORDS[(n * 7 + k * 13) % WORDS.length] ?? "word";
  const kind = KINDS[n % KINDS.length] ?? "basic";
  const asked = kind === "cloze" ? `{{c1::${word(0)}}}` : word(0);
  const front = `What does ${asked} mean in ${deckName}? (${String(n + 1)})\nThink of ${word(1)} first.`;
  const back = `It is the ${word(2)} of the ${word(3)}.`;
  const extra = n % 3 === 0 ? `See also ${word(4)}.` : "";
  // Sevenths: three never reviewed, two learning, two mastered; a third of
  // the reviewed ones are due.
  const progress: Progress = drawn?.progress ?? (n % 7 < 3 ? "new" : n % 7 < 5 ? "learning" : "mastered");
  const due = drawn?.due ?? (progress !== "new" && n % 3 === 0);
  const prompts = schedules(kind, front, progress, due, n, born);
  if (progress !== "new" && n % 11 === 3) {
    // One learnt and forgotten again and again.
    for (const s of prompts.values()) s.lapses = 5;
  }
  const tag = n % 5 === 0 ? TAGS[(n / 5) % TAGS.length] : undefined;
  return {
    id: id(3, n),
    deck,
    kind,
    front,
    back,
    extra,
    choices: [],
    changed: UNCHANGED,
    progress,
    prompts,
    folded: searched({ kind, front, back, extra }),
    added: born,
    ...(tag === undefined ? {} : { tags: [tag] }),
  };
}

/** Everything Drafts shows of a card, as one mark: the core hashes the same. */
function version(card: FakeCard): string {
  return JSON.stringify([card.kind, card.front, card.back, card.extra, card.tags ?? [], card.choices, card.draft ?? null, card.suggestion ?? null]);
}

/** Whether `shown` names a version of `card` it no longer has. */
function changedSince(card: FakeCard, shown: Record<string, string>): boolean {
  const was = shown[card.id];
  return was !== undefined && was !== version(card);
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

/** A list position: the tree key and id of the last row's deck, and its card's id. Keys can be shared deep down, so the deck's id goes too, as in the core. */
function encodeCursor(deckKey: string, deck: string, card: string): string {
  return `${encodeURIComponent(deckKey)}~${deck}~${card}`;
}

function decodeCursor(text: string): { key: string; deck: string; card: string } | null {
  const [key, deck, card, ...rest] = text.split("~");
  if (key === undefined || deck === undefined || card === undefined || rest.length > 0 || !ID.test(deck) || !ID.test(card)) {
    return null;
  }
  try {
    return { key: decodeURIComponent(key), deck, card };
  } catch {
    return null;
  }
}

/** Tree order: by key, then by id for decks that share one. */
function compareDeckPlaces(aKey: string, aId: string, bKey: string, bId: string): number {
  return aKey < bKey ? -1 : aKey > bKey ? 1 : aId < bId ? -1 : aId > bId ? 1 : 0;
}

function badInput(message: string): CoreError {
  return new CoreError({ kind: "badInput", message });
}

function gone(): CoreError {
  return new CoreError({ kind: "gone" });
}

/** `text` as an id, or a `badId` error. */
function parsedId(text: string): string {
  if (!ID.test(text)) {
    throw new CoreError({ kind: "badId", id: [...text].slice(0, 64).join("") });
  }
  return text;
}

/**
 * The user's day, worked out from its zone and instant as the core works it
 * out; `unknownZone` for a zone the time zone database doesn't hold, and
 * `badInput` for an instant more than 36 hours from now.
 */
function checkDay(day: Day): ZonedDay {
  if (!(Math.abs(day.now - Date.now()) <= DAY_WINDOW_MS)) {
    throw badInput(`no day is near the instant ${String(day.now)}`);
  }
  if (!isZone(day.zone)) {
    throw new CoreError({ kind: "unknownZone", zone: [...day.zone].slice(0, 64).join("") });
  }
  return dayIn(day.zone, day.now);
}

/** Mastered when every prompt the card asks is strong; otherwise learning (`progressOf` reads an unreviewed card as new). */
function progressNow(card: FakeCard): Progress {
  return keysOf(card.kind, card.front).every((k) => card.prompts.get(k)?.strong === true) ? "mastered" : "learning";
}

/** New until a prompt is reviewed; then how far along. */
function progressOf(card: FakeCard): Progress {
  const reviewed = [...card.prompts.values()].some((s) => s.due !== null);
  return !reviewed ? "new" : card.progress === "new" ? "learning" : card.progress;
}

/** `text` trimmed, or a `badName` error. */
function checkedName(text: string): string {
  const problem = nameProblem(text);
  if (problem) {
    throw new CoreError({ kind: "badName", reason: problem });
  }
  return trimmedName(text);
}

/** A card as the editor shows it. */
/** A real date written exactly `YYYY-MM-DD`, from year 1. */
function isDate(text: string): boolean {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(text);
  if (!m) return false;
  const [year, month, day] = [Number(m[1]), Number(m[2]), Number(m[3])];
  const leap = year % 4 === 0 && (year % 100 !== 0 || year % 400 === 0);
  const days = [31, leap ? 29 : 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][month - 1] ?? 0;
  return year >= 1 && day >= 1 && day <= days;
}

/** As the core keeps assessment dates: sorted, each once; a bad one is `badInput`. */
function sortedDates(list: readonly string[]): string[] {
  const bad = list.find((d) => !isDate(d));
  if (bad !== undefined) throw badInput(`${JSON.stringify(bad)} is not a date written YYYY-MM-DD`);
  return [...new Set(list)].sort();
}

function sameList(a: readonly string[], b: readonly string[]): boolean {
  return a.length === b.length && a.every((text, i) => text === b[i]);
}

/** The stamped fields `next` sets to something other than `card` has. */
function differing(next: Pick<FakeCard, "deck" | "kind" | "front" | "back" | "extra" | "choices" | "nice" | "tags">, card: FakeCard): string[] {
  return STAMPED.filter((field) => {
    if (field === "choices") return !sameList(next.choices, card.choices);
    if (field === "tags") return !sameList(next.tags ?? [], card.tags ?? []);
    return field === "nice" ? Boolean(next.nice) !== Boolean(card.nice) : next[field] !== card[field];
  });
}

/** `changed` with each of `fields` set to change number `n`. */
function changedNow(changed: Changes, fields: readonly string[], n: number): Changes {
  return STAMPED.map((field, at) => (fields.includes(field) ? n : (changed[at] ?? 0)));
}

/** Prompt keys as a card asks them: front, back, then by number. */
function inCardOrder(a: string, b: string): number {
  const place = (key: string) => (key === "front" ? -2 : key === "back" ? -1 : Number(key.slice(1)));
  return place(a) - place(b);
}

function editable(card: FakeCard): EditableCard {
  const { id: cardId, deck, kind, front, back, extra, choices } = card;
  const studied = [...card.prompts, ...(card.rested ?? [])].filter(([, s]) => s.last !== null).map(([key]) => key);
  return { id: cardId, deck, kind, front, back, extra, choices: [...choices], nice: card.nice ?? false, tags: [...(card.tags ?? [])], studied: studied.sort(inCardOrder), seen: seenOf(card.changed) };
}

/** `make`'s value, or its error, as a promise. */
function queued<T>(make: () => T): Promise<T> {
  try {
    return Promise.resolve(make());
  } catch (error) {
    return Promise.reject(error instanceof Error ? error : new Error(String(error)));
  }
}

/** A prompt as the core checks it when an answer is queued: the key, then the card's id. */
function checkedPrompt(prompt: PromptRef): void {
  if (!KEY.test(prompt.key)) {
    throw badInput(`not a prompt key: ${JSON.stringify([...prompt.key].slice(0, 16).join(""))}`);
  }
  parsedId(prompt.card);
}

const EDITOR_LABEL = new RegExp(`^[A-Za-z0-9_-]{1,${String(MAX_EDITOR_LABEL)}}$`);

/** An editor's label as the core checks it. */
function checkedEditor(editor: string): void {
  if (!EDITOR_LABEL.test(editor)) {
    throw badInput(`not an editor label: ${JSON.stringify([...editor].slice(0, 24).join(""))}`);
  }
}

/** An edit as the core checks it before writing: the card, the stamp, the deck, the sizes. */
function checkedEdit(cardId: string, seen: string, edit: CardEdit): void {
  parsedId(cardId);
  parsedSeen(seen);
  if (edit.deck !== undefined) {
    parsedId(edit.deck);
  }
  checkEdit(edit);
}

/** A card and an editor's label, checked in the core's order; the card's id. */
function checkedCardAndEditor(cardId: string, editor: string): string {
  const id = parsedId(cardId);
  checkedEditor(editor);
  return id;
}

/** What Rewind keeps of the made-up library at each point. */
interface FakeState {
  decks: FakeDeck[];
  collections: CollectionSummary[];
  archivedCollections: Set<string>;
  treeKeys: Map<string, string>;
  bin: Binned<FakeDeck, FakeCard>[];
  moves: number;
  cards: Map<string, FakeCard[]>;
  reviews: Map<string, FakeReview>;
  history: Map<string, string[]>;
  settings: Map<string, string>;
  lastFronts: Map<string, string>;
  lastDecks: Map<string, string>;
  drafts: Map<string, FakeCard>;
}

/** Empties `into` and fills it from `from`. */
function refill<K, V>(into: Map<K, V> | Set<K>, from: Map<K, V> | Set<K>): void {
  into.clear();
  if (into instanceof Map && from instanceof Map) {
    for (const [k, v] of from) into.set(k, v);
  } else if (into instanceof Set && from instanceof Set) {
    for (const k of from) into.add(k);
  }
}

/** The line sync gives while off, as the app says it. */
const SYNC_OFF = syncLine({ kind: "off" }, null, 0);

export class FakeCore implements CoreApi {
  /** Found by scripts/release-checks.sh: a release's page must never hold this core. */
  readonly mark = "kata-made-up-core";
  readonly #decks: FakeDeck[] = [];
  readonly #collections: CollectionSummary[];
  /** Collections archived (decision 118). */
  readonly #archivedCollections = new Set<string>();
  /** Each deck's key in tree order, as hex, kept by `#sortDecks`. */
  #treeKeys = new Map<string, string>();
  /** Deletes, kept for Recently deleted. */
  readonly #bin: Binned<FakeDeck, FakeCard>[] = [];
  /** Counts each parent set, so a loop is cut at the deck moved last. */
  #moves = 0;
  /** Each deck's cards in list order (by id). */
  readonly #cards = new Map<string, FakeCard[]>();
  readonly #cardsById = new Map<string, FakeCard>();
  /** Drafts waiting to be kept, apart from the decks' cards. */
  readonly #drafts = new Map<string, FakeCard>();
  /** Told when another app changes the library. */
  readonly #elsewhere = new Set<() => void>();
  #syncListsFail = false;
  #restoresFail: "unreadable" | "failed" | null = null;
  #opensFail: { kind: "notYet" | "failed"; message: string } | null = null;
  readonly #browseAsked = new Set<(query: string, card: string | null) => void>();
  /** Ports another app listens on, as Anki with AnkiConnect does on 8765. */
  readonly #takenPorts = new Set<number>();
  #connections: Connections = {
    on: false,
    port: 8765,
    key: "4f1c".repeat(16),
    allowed: [],
    state: "off",
    command: "/Users/someone/.local/bin/kata",
    installed: false,
  };
  /** Keys made so far, so each new one differs. */
  #keys = 0;
  readonly #failure: OpenFailure | undefined;
  readonly #broken: boolean;
  #writesFail = false;
  #listsFail = false;
  /** How long each answer takes to save, in ms, as on a busy library. */
  #writeDelay = 0;
  #deleteCountsFail = false;
  #checkDelay = 0;
  #studyDelay = 0;
  #statsDelay = 0;
  #statsFail = false;
  #holdUnused = false;
  #removalsFail = false;
  #heldUnused: (() => void) | null = null;
  #readsFail = false;
  #workloadFails = false;
  /** Every answer recorded, by review id. */
  readonly #reviews = new Map<string, FakeReview>();
  /**
   * This made-up library's own writer, which names its reviews: each one
   * opened has its own, as each core session writes as itself, so a review
   * id kept from one never names another's review.
   */
  readonly #device = crypto.randomUUID();
  /** Each prompt's live reviews, oldest first, by `card/key`. */
  readonly #history = new Map<string, string[]>();
  #made = 0;
  #seq = 0;
  /** The latest sorted list, and the instant its order goes by. */
  #sortedAt: { asked: string; at: number } | null = null;
  /** Counts changes to cards' decks, kinds, text and nice marks, for seen stamps. */
  #changes = 0;
  /** Answers and edits, written behind the page as the core writes them. */
  /** Settings that sync, by name, each value JSON text; read by today's view. */
  readonly #settings = new Map<string, string>();
  readonly #writes = new FakeWrites({
    review: (prompt, grade, mode, durationMs, at) => this.#reviewNow(prompt, grade, mode, durationMs, at),
    retract: (review) => {
      this.#retractNow(review);
    },
    edit: (card, seen, edit) => this.#editNow(card, seen, edit),
    delay: () => this.#writeDelay,
  });
  /** For tests: each answer as it is written, `card/key:grade`. */
  readonly answersWritten: string[] = [];
  /** Where quitting stands: as the core's, with what a held quit leaves. */
  #quit: "running" | "finishing" | { held: Unsaved } | "gone" = "running";
  /** Waiting for a held quit. */
  readonly #heldWaiters = new Set<(left: Unsaved) => void>();
  /** Deleted cards' fronts as they last read, as the core keeps them, to name them by. */
  readonly #lastFronts = new Map<string, string>();
  /** A deleted card's deck: the core keeps its prompts' deck for pricing their answers. */
  readonly #lastDecks = new Map<string, string>();
  /** What opening found of the writes kept last time, not yet told. */
  #notices: OpeningNotice[] = [];
  /** For tests: what quitting anyway kept, to hand the next made-up library as `unsaved`. */
  kept: KeptWrite[] | null = null;
  /** The library as each hour with writes ended, for Rewind. */
  readonly #rewinds = new FakeRewinds<FakeState>(() => this.#captured());

  readonly capabilities: Capabilities;
  /** The web demo's (`?build=demo`): resolves, or fails while `startAgainFails`; the page then reloads as made. */
  readonly startAgain?: () => Promise<void>;
  #startAgainFails = false;

  constructor(options: FakeOptions = SCREENSHOT) {
    this.capabilities = options.capabilities ?? EVERY_CAPABILITY;
    if (this.capabilities === DEMO_CAPABILITIES) {
      this.startAgain = () =>
        this.#startAgainFails
          ? Promise.reject(new CoreError({ kind: "failed", message: "The demo's core stopped." }))
          : Promise.resolve();
    }
    this.#syncChosen = options.firstLaunch !== true;
    const decks = options.decks ?? 0;
    const cards = options.cards ?? 0;
    this.#failure = options.failure;
    this.#broken = options.broken ?? false;
    this.#collections = (options.collections ?? COLLECTIONS).map((name, i) => ({ id: id(1, i), name }));
    this.#sortCollections();
    if (options.specs) {
      this.#drawn(options.specs);
    } else {
      this.#generated(decks, cards);
    }
    for (const [cardId, front] of Object.entries(options.changedElsewhere ?? {})) {
      const card = this.#cardsById.get(cardId);
      if (card) {
        this.#set(card, { front });
      }
    }
    for (const deleted of options.deletedElsewhere ?? []) {
      this.deleteCard(deleted);
      this.deleteDeck(deleted);
    }
    this.#writesFail = options.writesFail ?? false;
    const unsaved = options.unsaved ?? [];
    this.#notices =
      unsaved === "unreadable" ? [{ kind: "setAside", file: `unsaved-writes.unreadable-${String(Date.now())}.json` }] : this.#writes.replay(unsaved, (card) => this.#cardsById.get(card)?.front ?? this.#lastFronts.get(card) ?? "");
  }

  /** `decks` made-up decks sharing `cards` cards. */
  #generated(decks: number, cards: number): void {
    const born = Date.now();
    let n = 0;
    for (let i = 0; i < decks; i += 1) {
      const total = Math.floor(cards / decks) + (i < cards % decks ? 1 : 0);
      const name = NAMES[i % NAMES.length] ?? "Deck";
      const deck: FakeDeck = {
        id: id(2, i),
        name: i < NAMES.length ? name : `${name} ${String(Math.floor(i / NAMES.length) + 1)}`,
        collection: i % 4 === 3 ? null : (this.#collections[i % this.#collections.length]?.id ?? null),
        reviewedToday: Math.floor(total / 9),
        codeLanguage: "",
        assessments: [],
        nice: false,
        parent: null,
        archived: false,
        parentSet: 0,
      };
      const list: FakeCard[] = [];
      for (let k = 0; k < total; k += 1, n += 1) {
        const card = made(n, deck.id, deck.name, born);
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
    const born = Date.now();
    let n = 0;
    specs.forEach((s, i) => {
      const deck: FakeDeck = {
        id: id(2, i),
        name: s.name,
        collection: s.collection === null ? null : (this.#collections[s.collection]?.id ?? null),
        reviewedToday: s.reviewedToday,
        codeLanguage: "",
        assessments: [],
        nice: false,
        parent: null,
        archived: false,
        parentSet: 0,
      };
      const list: FakeCard[] = [];
      for (let k = 0; k < s.cards; k += 1, n += 1) {
        const progress: Progress = k < s.due ? "learning" : k < s.due + s.mastered ? "mastered" : "new";
        const card = made(n, deck.id, deck.name, born, { progress, due: k < s.due });
        list.push(card);
        this.#cardsById.set(card.id, card);
      }
      this.#decks.push(deck);
      this.#cards.set(deck.id, list);
    });
    this.#sortDecks();
  }

  appInfo(): Promise<AppInfo> {
    return Promise.resolve({ version: "0.1.0", renderVersion: 2, schemaVersion: 6 });
  }

  decks(day: Day): Promise<DeckList> {
    return this.#afterOwnWrites(() => this.#decksRead(day));
  }

  #decksRead(asked: Day): Promise<DeckList> {
    return this.#answer(() => {
      const day = checkDay(asked);
      this.#listsReadable();
      const begun = this.#begun(day);
      const slots = Math.max(0, this.#workload().newPerDay - begun.size);
      // The slots go to the library's oldest cards that need one, as Review all
      // takes them; one that is due counts as due, not new.
      const taken = new Map<string, number>();
      const hidden = this.#hidden();
      for (const card of this.#slotted([...this.#cardsById.values()].filter((c) => !c.suspended && !hidden.has(c.deck)), begun, slots)) {
        taken.set(card.deck, (taken.get(card.deck) ?? 0) + 1);
      }
      const places = this.#places();
      const studied = this.#lastStudied();
      // A deck's tree: its first new cards across every deck inside it, as Review due on it takes them.
      const treeNew = (deck: string) => {
        const cards = subtree(places, deck).flatMap((d) => (places.get(d)?.hidden ? [] : (this.#cards.get(d) ?? []).filter((c) => !c.suspended)));
        return this.#slotted(cards, begun, slots).length;
      };
      return {
        day: counted(day),
        decks: this.#decks
          .filter((d) => !places.get(d.id)?.hidden)
          .map((d) => ({ ...this.#summary(d, { day, begun, slots, taken }, places.get(d.id), studied), treeNewCards: treeNew(d.id) })),
      };
    });
  }

  hiddenDecks(day: Day): Promise<DeckSummary[]> {
    return this.#afterOwnWrites(() => this.#hiddenRead(day));
  }

  #hiddenRead(asked: Day): Promise<DeckSummary[]> {
    return this.#answer(() => {
      const day = checkDay(asked);
      this.#listsReadable();
      const begun = this.#begun(day);
      const places = this.#places();
      const studied = this.#lastStudied();
      // Hidden decks offer nothing to study and take none of the day's slots;
      // the slots left are the library's, as for every deck.
      const slots = Math.max(0, this.#workload().newPerDay - begun.size);
      return this.#decks.filter((d) => places.get(d.id)?.hidden).map((d) => this.#summary(d, { day, begun, slots, taken: new Map() }, places.get(d.id), studied));
    });
  }

  collections(): Promise<CollectionSummary[]> {
    return this.#answer(() => {
      this.#listsReadable();
      // An archived collection is listed by Archived, not offered as a place.
      return this.#collections.filter((c) => !this.#archivedCollections.has(c.id)).map((c) => ({ ...c }));
    });
  }

  browse(query: BrowseQuery, after: string | null, limit: number): Promise<BrowsePage> {
    return this.#afterOwnWrites(() => this.#browseRead(query, after, limit));
  }

  #browseRead(query: BrowseQuery, after: string | null, limit: number): Promise<BrowsePage> {
    return this.#answer(() => this.#page(query, after, 0, limit));
  }

  browseAt(query: BrowseQuery, index: number, limit: number): Promise<BrowsePage> {
    return this.#afterOwnWrites(() => this.#browseAtRead(query, index, limit));
  }

  #browseAtRead(query: BrowseQuery, index: number, limit: number): Promise<BrowsePage> {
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
    // In one deck: its cards and those of every deck inside it, or its own only.
    const within = query.deck === null ? null : new Set(query.own === true ? [parsedId(query.deck)] : subtree(this.#places(), parsedId(query.deck)));
    const words = fold(query.text)
      .split(/\s+/)
      .filter((w) => w !== "");
    const studied = this.#lastStudied();
    const hidden = this.#hidden();
    if (query.sort) return this.#sortedPage(query, query.sort, { within, words, studied, hidden }, after, skip, limit);
    const cursor = after === null ? null : decodeCursor(after);
    if (after !== null && cursor === null) {
      throw badInput("that list position is not one a page gave");
    }
    const matches = (card: FakeCard): boolean => words.every((w) => card.folded.includes(w)) && passes(query, this.#listed(card, studied, hidden));
    const rows: BrowseRow[] = [];
    let total = 0;
    let more = false;
    // The first page counts every match; later ones seek to the cursor and stop at the page's end.
    decks: for (const d of this.#decks) {
      const key = this.#treeKeys.get(d.id) ?? "";
      const place = cursor === null ? 1 : compareDeckPlaces(key, d.id, cursor.key, cursor.deck);
      if ((within !== null && !within.has(d.id)) || place < 0) {
        continue;
      }
      const list = this.#cards.get(d.id) ?? [];
      const start = cursor !== null && place === 0 ? firstAfter(list, cursor.card) : 0;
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
          rows.push(this.#listed(card, studied, hidden).row);
        } else {
          more = true;
          if (cursor !== null) {
            break decks;
          }
        }
      }
    }
    const last = rows.at(-1);
    const lastKey = last ? this.#treeKeys.get(last.deck) : undefined;
    return {
      total: after === null ? total : null,
      rows,
      next: more && last && lastKey !== undefined ? encodeCursor(lastKey, last.deck, last.id) : null,
    };
  }

  /** The card as a list shows and filters it, `studied` holding when each was last answered. */
  #listed(card: FakeCard, studied: ReadonlyMap<string, number>, hidden: ReadonlySet<string>, now = Date.now()): Listed {
    const prompts = [...card.prompts.values()];
    const dues = card.suspended || hidden.has(card.deck) ? [] : prompts.flatMap((s) => s.due ?? []);
    const lasts = [...prompts.map((s) => s.last), studied.get(card.id) ?? null].filter((at) => at !== null);
    // The weakest prompt's interval, and nothing while one is still to be asked.
    const days = prompts.map((s) => (s.due === null || s.last === null ? 0 : Math.floor((s.due - s.last) / DAY_MS)));
    return {
      row: {
        id: card.id,
        deck: card.deck,
        kind: card.kind,
        front: firstLine(listedFront(card)),
        state: this.#state(card, hidden.has(card.deck), now),
        draft: null,
        due: dues.length > 0 ? Math.min(...dues) : null,
        studied: lasts.length > 0 ? Math.max(...lasts) : null,
        added: card.added,
        known: progressOf(card) === "new" ? null : Math.min(...days),
        suspended: card.suspended ?? false,
      },
      tags: card.tags ?? [],
      lapses: Math.max(0, ...prompts.map((s) => s.lapses ?? 0)),
    };
  }

  /** A page of the cards `query` matches, sorted: each names the row after it. */
  #sortedPage(
    query: BrowseQuery,
    sort: CardSort,
    { within, words, studied, hidden }: { within: ReadonlySet<string> | null; words: readonly string[]; studied: ReadonlyMap<string, number>; hidden: ReadonlySet<string> },
    after: string | null,
    skip: number,
    limit: number,
  ): BrowsePage {
    const from = after === null ? skip : readRowPosition(after);
    if (from === null) throw badInput("that list position is not one a page gave");
    const now = Date.now();
    // Scrolling on keeps to the instant the list was last read from its top or by row number,
    // so a card that comes due meanwhile moves no row, as in the core (which also works the
    // order out again after a write; lists read by row number then).
    const asked = JSON.stringify(query);
    const at = after !== null && this.#sortedAt?.asked === asked ? this.#sortedAt.at : now;
    this.#sortedAt = { asked, at };
    const matched: BrowseRow[] = [];
    for (const card of this.#cardsById.values()) {
      if ((within !== null && !within.has(card.deck)) || !words.every((w) => card.folded.includes(w))) continue;
      const listed = this.#listed(card, studied, hidden, at);
      if (passes(query, listed)) matched.push(listed.row);
    }
    // Each row says how its card stands now.
    const rows = sorted(matched, sort)
      .slice(from, from + limit)
      .map((row) => {
        const card = this.#cardsById.get(row.id);
        return card ? this.#listed(card, studied, hidden, now).row : row;
      });
    const end = from + rows.length;
    return { total: after === null ? matched.length : null, rows, next: rows.length > 0 && end < matched.length ? rowPosition(end) : null };
  }

  tagsUsed(deck: string | null): Promise<string[]> {
    return this.#afterOwnWrites(() =>
      this.#answer(() => {
        const within = deck === null ? null : new Set(subtree(this.#places(), parsedId(deck)));
        return eachTagOnce([...this.#cardsById.values()].flatMap((c) => (within === null || within.has(c.deck) ? (c.tags ?? []) : [])));
      }),
    );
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
        ...fieldsHtml(card),
        state: this.#state(card, this.#hidden().has(card.deck)),
        suspended: card.suspended ?? false,
        tags: [...(card.tags ?? [])],
        brokenBoxes: card.kind === "picture" ? readPicture(card.front).broken : [],
      };
    });
  }

  createDeck(name: string, collection: string | null): Promise<string> {
    this.#beforeWrite();
    return this.#answer(() => {
      const checked = checkedName(name);
      const into = collection === null ? null : this.#liveCollection(collection, true);
      this.#made += 1;
      const deck: FakeDeck = { id: id(4, this.#made), name: checked, collection: into, reviewedToday: 0, codeLanguage: "", assessments: [], nice: false, parent: null, archived: false, parentSet: 0, edited: Date.now() };
      this.#decks.push(deck);
      this.#cards.set(deck.id, []);
      this.#sortDecks();
      return deck.id;
    });
  }

  createCollection(name: string): Promise<string> {
    this.#beforeWrite();
    return this.#answer(() => {
      const checked = checkedName(name);
      this.#made += 1;
      const collection = { id: id(5, this.#made), name: checked };
      this.#collections.push(collection);
      this.#sortCollections();
      return collection.id;
    });
  }

  renameDeck(deckId: string, name: string): Promise<void> {
    this.#beforeWrite();
    return this.#answer(() => {
      // As in the core: the id, then the name, then whether the deck is there.
      parsedId(deckId);
      const checked = checkedName(name);
      const deck = this.#liveDeck(deckId, true);
      deck.name = checked;
      deck.edited = Date.now();
      this.#sortDecks();
    });
  }

  renameCollection(collectionId: string, name: string): Promise<void> {
    this.#beforeWrite();
    return this.#answer(() => {
      parsedId(collectionId);
      const checked = checkedName(name);
      const live = this.#liveCollection(collectionId, true);
      const found = this.#collections.find((c) => c.id === live);
      if (found) found.name = checked;
      this.#sortCollections();
    });
  }

  moveDecks(ids: readonly string[], parent: string | null, collection: string | null): Promise<void> {
    this.#beforeWrite();
    return this.#slowly(() => {
      // As the command: every id, then whether each is there.
      for (const deckId of ids) parsedId(deckId);
      if (parent !== null) parsedId(parent);
      if (collection !== null) parsedId(collection);
      this.#moveAll(ids, parent, () => (collection === null ? null : this.#liveCollection(collection, true)));
    });
  }

  moveDecksToNew(ids: readonly string[], name: string): Promise<string> {
    this.#beforeWrite();
    return this.#slowly(() => {
      for (const deckId of ids) parsedId(deckId);
      if (ids.length === 0) throw new CoreError({ kind: "badInput", message: "no decks to move" });
      const checked = checkedName(name);
      this.#made += 1;
      const made = id(5, this.#made);
      this.#moveAll(ids, null, () => made);
      this.#collections.push({ id: made, name: checked });
      this.#sortCollections();
      return made;
    });
  }

  /** `run` once the set delay for writes has passed. */
  #slowly<T>(run: () => T): Promise<T> {
    if (this.#writeDelay === 0) return this.#answer(run);
    const ms = this.#writeDelay;
    return new Promise((resolve) => setTimeout(resolve, ms)).then(() => this.#answer(run));
  }

  /** Those of `ids` not inside another of them, each once; every one must be live. */
  #outermost(ids: readonly string[]): FakeDeck[] {
    const decks = [...new Set(ids)].map((deckId) => this.#liveDeck(deckId, true));
    const places = this.#places();
    const inside = new Set(decks.flatMap((d) => subtree(places, d.id).filter((held) => held !== d.id)));
    return decks.filter((d) => !inside.has(d.id));
  }

  /** Move decks, all or none: everything is checked before anything changes. */
  #moveAll(ids: readonly string[], parent: string | null, collection: () => string | null): void {
    const under = parent === null ? null : this.#liveDeck(parent, true).id;
    const decks = this.#outermost(ids);
    if (under !== null) {
      const places = this.#places();
      if (decks.some((d) => subtree(places, d.id).includes(under))) throw badInput("A deck can't go inside itself.");
    }
    const into = under === null ? collection() : null;
    for (const deck of decks) {
      deck.parent = under;
      if (under === null) {
        deck.collection = into;
        // Its collection is chosen now, so a deleted one it was in no longer takes it back.
        for (const binned of this.#bin) binned.members = binned.members.filter((member) => member !== deck.id);
      }
      this.#moves += 1;
      deck.parentSet = this.#moves;
      deck.edited = Date.now();
    }
    this.#sortDecks();
  }

  setArchived(kind: "deck" | "collection", targetId: string, archived: boolean): Promise<void> {
    this.#beforeWrite();
    return this.#slowly(() => {
      this.#writable();
      if (kind !== "deck" && kind !== "collection") throw new CoreError({ kind: "badId", id: [...String(kind)].slice(0, 64).join("") });
      parsedId(targetId);
      if (kind === "deck") {
        const deck = this.#liveDeck(targetId, true);
        deck.archived = archived;
        deck.edited = Date.now();
      } else {
        const collection = this.#liveCollection(targetId, true);
        if (archived) this.#archivedCollections.add(collection);
        else this.#archivedCollections.delete(collection);
      }
    });
  }

  archiveDecks(ids: readonly string[]): Promise<void> {
    this.#beforeWrite();
    return this.#slowly(() => {
      this.#writable();
      for (const deckId of ids) parsedId(deckId);
      for (const deck of this.#outermost(ids)) {
        deck.archived = true;
        deck.edited = Date.now();
      }
    });
  }

  deleteCounts(ids: readonly string[]): Promise<DeleteCounts> {
    return this.#answer(() => {
      if (this.#deleteCountsFail) throw new CoreError({ kind: "failed", message: "database is locked" });
      for (const deckId of ids) parsedId(deckId);
      const places = this.#places();
      return this.#countsOf(this.#outermost(ids).flatMap((d) => subtree(places, d.id)));
    });
  }

  collectionCounts(collectionId: string): Promise<DeleteCounts> {
    return this.#answer(() => {
      if (this.#deleteCountsFail) throw new CoreError({ kind: "failed", message: "database is locked" });
      parsedId(collectionId);
      return this.#countsOf(this.#decksIn(this.#liveCollection(collectionId, true)));
    });
  }

  #countsOf(decks: readonly string[]): DeleteCounts {
    return { decks: decks.length, cards: this.#cardsIn(decks) };
  }

  /** The decks in a collection, archived ones too, each before what it holds. */
  #decksIn(collection: string): string[] {
    const places = this.#places();
    const tops = this.#decks.filter((d) => places.get(d.id)?.collection === collection && places.get(d.id)?.parent === null);
    return tops.flatMap((d) => subtree(places, d.id));
  }

  deleteDecks(ids: readonly string[]): Promise<DeleteCounts> {
    this.#beforeWrite();
    return this.#slowly(() => {
      for (const deckId of ids) parsedId(deckId);
      const total = { decks: 0, cards: 0 };
      // One time for them all, as the core's one write has.
      const at = Date.now();
      for (const deck of this.#outermost(ids)) {
        const taken = this.#take(subtree(this.#places(), deck.id), { kind: "deck", id: deck.id }, deck.name, at);
        total.decks += taken.decks.length;
        total.cards += taken.cards.length;
      }
      return total;
    });
  }

  deleteCollection(collectionId: string, keepDecks: boolean): Promise<DeleteCounts> {
    this.#beforeWrite();
    return this.#slowly(() => {
      parsedId(collectionId);
      const found = this.#liveCollection(collectionId, true);
      const name = this.#collections.find((c) => c.id === found)?.name ?? "";
      const taken = this.#take(keepDecks ? [] : this.#decksIn(found), { kind: "collection", id: found }, name);
      this.#collections.splice(this.#collections.findIndex((c) => c.id === found), 1);
      taken.archived = this.#archivedCollections.delete(found);
      // What it named stays named, so bringing it back takes back those not moved since.
      for (const deck of this.#decks) {
        if (deck.collection !== found) continue;
        deck.collection = null;
        taken.members.push(deck.id);
      }
      // Those deleted before it name it too.
      for (const deck of this.#bin.flatMap((b) => (b === taken ? [] : b.decks))) if (deck.collection === found) taken.members.push(deck.id);
      return { decks: taken.decks.length, cards: taken.cards.length };
    });
  }

  archived(): Promise<Archived[]> {
    return this.#answer(() => {
      const places = this.#places();
      const rows: Archived[] = this.#decks
        .filter((d) => d.archived)
        .map((d) => {
          const held = subtree(places, d.id);
          return { what: { kind: "deck", id: d.id }, name: d.name, decks: held.length, cards: this.#cardsIn(held) };
        });
      for (const c of this.#collections.filter((c) => this.#archivedCollections.has(c.id))) {
        const held = this.#decksIn(c.id);
        rows.push({ what: { kind: "collection", id: c.id }, name: c.name, decks: held.length, cards: this.#cardsIn(held) });
      }
      return rows.sort((a, b) => compare(sortKey(a.name), sortKey(b.name)) || compare(`${a.what.kind}${a.what.id}`, `${b.what.kind}${b.what.id}`));
    });
  }

  recentlyDeleted(): Promise<Deleted[]> {
    return this.#answer(() => recent(this.#bin, Date.now(), (id) => this.#deckName(id)));
  }

  restoreDeleted(what: EntityRef): Promise<void> {
    this.#beforeWrite();
    return this.#answer(() => {
      parsedId(what.id);
      const at = this.#bin.findIndex((b) => sameThing(b.what, what));
      const binned = this.#bin[at];
      if (!binned) throw gone();
      const liveCollections = new Set(this.#collections.map((c) => c.id));
      if (what.kind === "collection") {
        this.#collections.push({ id: what.id, name: binned.name });
        if (binned.archived) this.#archivedCollections.add(what.id);
        this.#sortCollections();
        liveCollections.add(what.id);
        for (const deck of this.#decks) {
          if (binned.members.includes(deck.id) && deck.collection === null) deck.collection = what.id;
        }
        // Those kept and deleted since name it still.
        for (const deck of this.#bin.flatMap((b) => b.decks)) if (binned.members.includes(deck.id)) deck.collection = what.id;
      }
      // A card brings its deleted deck back with it, as in the core; the deck's other cards stay with their delete.
      const card = binned.cards[0];
      const holder = what.kind === "card" && card && !this.#cards.has(card.deck) ? this.#bin.find((b) => b.decks.some((d) => d.id === card.deck)) : undefined;
      const carried = holder?.decks.find((d) => d.id === card?.deck);
      if (what.kind === "card" && card && !this.#cards.has(card.deck) && !carried) throw gone();
      const decks = carried ? [carried] : binned.decks;
      if (holder && carried) holder.decks.splice(holder.decks.indexOf(carried), 1);
      for (const deck of decks) {
        if (deck.collection !== null && !liveCollections.has(deck.collection)) deck.collection = null;
        // Back in no collection, it isn't taken by one that comes back later; one a card carries back still names it.
        for (const other of this.#bin) if (other !== binned && !carried) other.members = other.members.filter((member) => member !== deck.id);
        this.#decks.push(deck);
        this.#cards.set(deck.id, []);
      }
      for (const c of binned.cards) {
        // A discarded draft comes back a draft, as in the core.
        if (c.draft) {
          this.#drafts.set(c.id, c);
          continue;
        }
        const list = this.#cards.get(c.deck) ?? [];
        list.splice(firstAfter(list, c.id), 0, c);
        this.#cards.set(c.deck, list);
        this.#cardsById.set(c.id, c);
        this.#lastFronts.delete(c.id);
        this.#lastDecks.delete(c.id);
      }
      this.#bin.splice(at, 1);
      if (holder && holder.decks.length === 0 && holder.cards.length === 0) this.#bin.splice(this.#bin.indexOf(holder), 1);
      this.#sortDecks();
    });
  }

  /** The live cards in `decks`, drafts included, as the core counts them. */
  #cardsIn(decks: readonly string[]): number {
    const held = new Set(decks);
    let drafts = 0;
    for (const draft of this.#drafts.values()) if (held.has(draft.deck)) drafts += 1;
    return decks.reduce((sum, d) => sum + (this.#cards.get(d)?.length ?? 0), drafts);
  }

  /** Delete these decks (each before what it holds) and their cards, as one delete. */
  #take(decks: readonly string[], what: EntityRef, name: string, at = Date.now()): Binned<FakeDeck, FakeCard> {
    const binned: Binned<FakeDeck, FakeCard> = { what, at, name, decks: [], cards: [], members: [] };
    for (const deckId of decks) {
      const place = this.#decks.findIndex((d) => d.id === deckId);
      const deck = this.#decks[place];
      if (!deck) continue;
      this.#decks.splice(place, 1);
      binned.decks.push(deck);
      for (const card of this.#cards.get(deckId) ?? []) {
        this.#cardsById.delete(card.id);
        this.#lastFronts.set(card.id, card.front);
        this.#lastDecks.set(card.id, card.deck);
        binned.cards.push(card);
      }
      this.#cards.delete(deckId);
      // Its drafts go with it, and come back drafts.
      for (const draft of [...this.#drafts.values()].filter((d) => d.deck === deckId)) {
        this.#drafts.delete(draft.id);
        binned.cards.push(draft);
      }
    }
    this.#bin.push(binned);
    this.#sortDecks();
    return binned;
  }

  study(query: StudyQuery, after: string | null, limit: number): Promise<StudyPage> {
    return this.#afterWrites(() => this.#studyRead(query, after, limit));
  }

  #studyRead(query: StudyQuery, after: string | null, limit: number): Promise<StudyPage> {
    if (this.#studyDelay > 0) {
      const ms = this.#studyDelay;
      return new Promise((resolve) => setTimeout(resolve, ms)).then(() => this.#study(query, after, limit));
    }
    return this.#study(query, after, limit);
  }

  #study(query: StudyQuery, after: string | null, limit: number): Promise<StudyPage> {
    return this.#answer(() => {
      if (after !== null && this.#readsFail) {
        throw new CoreError({ kind: "failed", message: "database is locked" });
      }
      const day = checkDay(query.day);
      const workload = this.#workload();
      const ask = query.mode === "flip" ? (query.ask ?? "today") : null;
      // A later page keeps the kind its session began with, as in the core.
      const todays = after !== null ? after.startsWith("t.") : workload.dailyMinutes !== null || holidayEnd(workload, day.localDay) !== null;
      if (ask === "early" || (ask === "today" && todays)) {
        return todayPage(this.#todaySource(day), query, day, after, limit, Date.now(), (p) => this.#flipPrompt(p));
      }
      return studyPage(this.#source(this.#inScope(query.scope), day), query, after, limit);
    });
  }

  today(asked: Day): Promise<Today> {
    return this.#afterWrites(() =>
      this.#answer(() => {
        const day = checkDay(asked);
        return offer(this.#todaySource(day), day, Date.now()).today;
      }),
    );
  }

  catchingUp(asked: Day): Promise<number | null> {
    return this.#afterWrites(() =>
      this.#answer(() => {
        const day = checkDay(asked);
        return offer(this.#todaySource(day), day, Date.now(), "catchingUp").catchingUpDays;
      }),
    );
  }

  review(prompt: PromptRef, grade: Grade, mode: StudyMode, durationMs: number): Promise<Queued> {
    return queued(() => {
      checkedPrompt(prompt);
      return { ticket: this.#writes.review(prompt, grade, mode, durationMs) };
    });
  }

  /** Write an answer given at `at`; the review's id. */
  #reviewNow(prompt: PromptRef, grade: Grade, mode: StudyMode, durationMs: number, at: number): string {
    this.#beforeWrite();
    this.#usable();
    this.#writable();
    const { card, key, schedule } = this.#asked(prompt);
    const when = schedule.last === null ? at : Math.max(at, schedule.last + 1);
    const interval = grade === "again" ? INTERVAL_MS.again : INTERVAL_MS[grade] * 2 ** schedule.reps;
    this.#seq += 1;
    const review = `${this.#device}:${String(this.#seq)}`;
    this.#reviews.set(review, { card: card.id, deck: card.deck, key, at: when, grade, mode, durationMs, before: schedule, live: true });
    const history = this.#history.get(`${card.id}/${key}`) ?? [];
    history.push(review);
    this.#history.set(`${card.id}/${key}`, history);
    card.prompts.set(key, { due: when + interval, last: when, reps: schedule.reps + 1, strong: interval >= MASTERED_MS, lapses: (schedule.lapses ?? 0) + (grade === "again" && schedule.reps > 0 ? 1 : 0) });
    card.progress = progressNow(card);
    this.answersWritten.push(`${card.id}/${key}:${grade}`);
    return review;
  }

  retract(ticket: string): Promise<void> {
    return queued(() => {
      this.#writes.retract(ticket);
    });
  }

  #retractNow(review: string): void {
    this.#beforeWrite();
    this.#usable();
    this.#writable();
    const record = this.#reviews.get(review);
    if (!record) {
      throw gone();
    }
    if (!record.live) {
      return;
    }
    this.#forgetAnswer(review, record);
  }

  /** Undoes a live answer: no longer counted, nor in its card's schedule. */
  #forgetAnswer(review: string, record: FakeReview): void {
    record.live = false;
    const history = this.#history.get(`${record.card}/${record.key}`) ?? [];
    const card = this.#cardsById.get(record.card) ?? this.#binnedCard(record.card);
    // The latest answer is undone exactly; an older one is only forgotten,
    // as the fake can't work a schedule out again.
    if (history.at(-1) === review && card) {
      // One the card no longer asks stays that way.
      const holds = card.prompts.has(record.key) ? card.prompts : card.rested;
      holds?.set(record.key, record.before);
      card.progress = progressNow(card);
    }
    const at = history.indexOf(review);
    if (at >= 0) history.splice(at, 1);
  }

  /** A deleted card, as its delete keeps it. */
  #binnedCard(cardId: string): FakeCard | undefined {
    for (const binned of this.#bin) {
      const card = binned.cards.find((c) => c.id === cardId);
      if (card) return card;
    }
    return undefined;
  }

  settleWrites(): Promise<WriteState> {
    return this.#writes.settle();
  }

  retryWrites(): Promise<void> {
    this.#writes.retry();
    return Promise.resolve();
  }

  /** For tests, as quitting does: write everything queued now. */
  drain(): Promise<void> {
    return this.#writes.drain();
  }

  /** For tests, as closing the window does: write what is queued, then go, or hold the quit while a write fails. */
  async requestQuit(): Promise<void> {
    if (this.#quit !== "running") {
      return;
    }
    this.#quit = "finishing";
    this.#writes.close();
    await this.#finish();
  }

  /** For tests: the app went. */
  get gone(): boolean {
    return this.#quit === "gone";
  }

  openingNotices(): Promise<OpeningNotice[]> {
    return queued(() => {
      this.#usable();
      const told = this.#notices;
      this.#notices = [];
      return told;
    });
  }

  keptWritten(): Promise<OpeningNotice[]> {
    return this.#writes.keptWritten();
  }

  quitHeld(): Promise<Unsaved> {
    const quit = this.#quit;
    if (typeof quit === "object") {
      return Promise.resolve(quit.held);
    }
    return new Promise((resolve) => this.#heldWaiters.add(resolve));
  }

  retryQuit(): Promise<Unsaved | null> {
    const quit = this.#quit;
    if (quit === "gone") {
      return Promise.resolve(null);
    }
    if (typeof quit !== "object") {
      return Promise.resolve(this.#writes.unsaved());
    }
    this.#quit = "finishing";
    return this.#finish();
  }

  async quitAnyway(): Promise<void> {
    if (typeof this.#quit === "object") {
      this.#quit = "finishing";
      this.kept = await this.#writes.keep();
      this.#quit = "gone";
    }
    if (this.#quit !== "gone") {
      throw new CoreError({ kind: "failed", message: "the quit isn't held" });
    }
  }

  /** Write what is queued, a failed write tried again first; `null` once all is written and the app goes. */
  async #finish(): Promise<Unsaved | null> {
    this.#writes.retry();
    await this.#writes.drain();
    const left = this.#writes.unsaved();
    if (left.answers + left.edits + left.undos === 0) {
      this.#quit = "gone";
      return null;
    }
    this.#quit = { held: left };
    for (const waiter of [...this.#heldWaiters]) {
      waiter(left);
    }
    this.#heldWaiters.clear();
    return left;
  }

  checkTyped(prompt: PromptRef, given: string, accents: Accents): Promise<TypedVerdict> {
    if (this.#checkDelay > 0) {
      const ms = this.#checkDelay;
      return new Promise((resolve) => setTimeout(resolve, ms)).then(() => this.#check(prompt, given, accents));
    }
    return this.#check(prompt, given, accents);
  }

  #check(prompt: PromptRef, given: string, accents: Accents): Promise<TypedVerdict> {
    return this.#answer(() => {
      const { card, key } = this.#asked(prompt, given);
      const answer = answerOf(card.kind, key, card.front, card.back);
      if (!answer) {
        throw badInput("this prompt has no answer to type");
      }
      return { right: typedMatches(answer, given, accents), expected: answer.text };
    });
  }

  nextDue(scope: Scope, asked: Day): Promise<NextDue | null> {
    return this.#answer(() => {
      checkDay(asked);
      const now = Date.now();
      let next: number | null = null;
      for (const card of this.#inScope(scope)) {
        for (const { due } of card.prompts.values()) {
          if (due !== null && due > now && (next === null || due < next)) {
            next = due;
          }
        }
      }
      return next === null ? null : { at: next, localDay: dayIn(asked.zone, next).localDay };
    });
  }

  launched(): Promise<void> {
    return Promise.resolve();
  }

  addCards(deckId: string, cards: CardInput[]): Promise<string[]> {
    this.#beforeWrite();
    return this.#writeAfterWrites(() => this.#addCardsRead(deckId, cards));
  }

  #addCardsRead(deckId: string, cards: CardInput[]): Promise<string[]> {
    if (this.#writeDelay > 0) {
      const ms = this.#writeDelay;
      return new Promise((resolve) => setTimeout(resolve, ms)).then(() => this.#addCards(deckId, cards));
    }
    return this.#addCards(deckId, cards);
  }

  #addCards(deckId: string, cards: CardInput[]): Promise<string[]> {
    return this.#answer(() => {
      // As in the core: the id, the cards, the deck (a read), then the write.
      parsedId(deckId);
      cards.forEach(checkCard);
      const deck = this.#liveDeck(deckId, true);
      this.#writable();
      const list = this.#cards.get(deck.id) ?? [];
      this.#changes += 1;
      return cards.map((input) => {
        this.#made += 1;
        const card: FakeCard = {
          id: id(7, this.#made),
          deck: deck.id,
          kind: input.kind,
          front: input.front,
          back: input.back,
          extra: input.extra,
          choices: [...input.choices],
          changed: STAMPED.map(() => this.#changes),
          progress: "new",
          prompts: schedules(input.kind, input.front, "new", false, 0, Date.now()),
          folded: searched(input),
          added: Date.now(),
          tags: [...(input.tags ?? [])],
        };
        list.push(card);
        this.#cardsById.set(card.id, card);
        return card.id;
      });
    });
  }

  cardForEdit(cardId: string): Promise<EditableCard | null> {
    return this.#afterWrites(() => this.#cardForEditRead(cardId));
  }

  #cardForEditRead(cardId: string): Promise<EditableCard | null> {
    return this.#answer(() => {
      const card = this.#cardsById.get(parsedId(cardId));
      return card ? editable(card) : null;
    });
  }

  editCard(cardId: string, seen: string, edit: CardEdit): Promise<EditOutcome> {
    return this.#writeAfterWrites(() => this.#editCardRead(cardId, seen, edit));
  }

  #editCardRead(cardId: string, seen: string, edit: CardEdit): Promise<EditOutcome> {
    return this.#answer(() => {
      checkedEdit(cardId, seen, edit);
      return this.#editNow(cardId, seen, edit);
    });
  }

  suspendCard(cardId: string, on: boolean): Promise<void> {
    this.#beforeWrite();
    return this.#writeAfterWrites(() =>
      this.#answer(() => {
        const card = this.#cardsById.get(parsedId(cardId));
        this.#writable();
        if (!card) throw new CoreError({ kind: "gone" });
        if (Boolean(card.suspended) === on) return;
        card.suspended = on;
        card.edited = Date.now();
      }),
    );
  }

  editCardLater(cardId: string, editor: string, seen: string, edit: CardEdit): Promise<number> {
    return queued(() => {
      checkedEditor(editor);
      checkedEdit(cardId, seen, edit);
      return this.#writes.editLater(parsedId(cardId), editor, seen, edit);
    });
  }

  settleEdit(cardId: string, editor: string): Promise<SettledEdit | null> {
    return queued(() => checkedCardAndEditor(cardId, editor)).then((id) => this.#writes.settleEdit(id, editor));
  }

  flushEdit(cardId: string, editor: string): Promise<SettledEdit | null> {
    return queued(() => checkedCardAndEditor(cardId, editor)).then((id) => this.#writes.flushEdit(id, editor));
  }

  discardEdit(cardId: string, editor: string): Promise<void> {
    return queued(() => {
      this.#writes.discardEdit(checkedCardAndEditor(cardId, editor), editor);
    });
  }

  /** Write a checked edit if none of the fields it sets changed since `seen`, field by field, as the core's: its stamp then moves on only for those. */
  #editNow(cardId: string, seen: string, edit: CardEdit): EditOutcome {
    this.#beforeWrite();
    this.#usable();
    const read = parsedSeen(seen);
    const deck = edit.deck === undefined ? undefined : parsedId(edit.deck);
    this.#writable();
    const card = this.#cardsById.get(parsedId(cardId));
    if (!card) {
      return { kind: "gone" };
    }
    const fields = STAMPED.filter((field) => edit[field] !== undefined);
    if (metBy(fields).some((at) => card.changed[at] !== read[at])) {
      return { kind: "changedElsewhere", card: editable(card) };
    }
    if (deck !== undefined) {
      this.#liveDeck(deck, true);
    }
    this.#set(card, deck === undefined ? edit : { ...edit, deck });
    return { kind: "saved", seen: seenOf(STAMPED.map((field, at) => (fields.includes(field) ? card.changed[at] : read[at]) ?? 0)) };
  }

  addMedia(bytes: Uint8Array): Promise<string> {
    const kept = () => this.#answer(() => null).then(() => mediaPath(bytes));
    if (this.#writeDelay > 0) {
      const ms = this.#writeDelay;
      return new Promise((resolve) => setTimeout(resolve, ms)).then(kept);
    }
    return kept();
  }

  setDeckLanguage(deckId: string, language: string): Promise<void> {
    this.#beforeWrite();
    if (this.#writeDelay > 0) {
      const ms = this.#writeDelay;
      return new Promise((resolve) => setTimeout(resolve, ms)).then(() => this.#setDeckLanguage(deckId, language));
    }
    return this.#setDeckLanguage(deckId, language);
  }

  #setDeckLanguage(deckId: string, language: string): Promise<void> {
    return this.#answer(() => {
      parsedId(deckId);
      checkLanguage(language);
      const deck = this.#liveDeck(deckId, true);
      if (deck.codeLanguage !== language) {
        deck.codeLanguage = language;
        deck.edited = Date.now();
      }
    });
  }

  studyCard(cardId: string, mode: StudyMode): Promise<StudyPrompt[]> {
    return this.#afterWrites(() => this.#studyCardRead(cardId, mode));
  }

  #studyCardRead(cardId: string, mode: StudyMode): Promise<StudyPrompt[]> {
    return this.#answer(() => {
      const card = this.#cardsById.get(parsedId(cardId));
      if (!card || card.suspended || this.#hidden().has(card.deck)) {
        return [];
      }
      const deckCards = (this.#cards.get(card.deck) ?? []).filter((c) => !c.suspended);
      // The UTC day, as the core reads one card.
      return cardPrompts(this.#source(deckCards, dayIn("UTC", Date.now())), card, mode, deckCards);
    });
  }

  #clang: Uint8Array | null = null;

  /** Kept in memory: the download's own check is the browser tests' to make. */
  clangFormat(): Promise<Uint8Array | null> {
    return Promise.resolve(this.#clang);
  }

  keepClangFormat(bytes: Uint8Array): Promise<void> {
    this.#clang = bytes;
    return Promise.resolve();
  }

  readonly #imports = new FakeImports();
  /** The archived collections each import's plan restores, by import. */
  readonly #importRestores = new Map<ImportId, readonly CollectionSummary[]>();

  importFile(file: File, sent?: (bytes: number) => void): Promise<ImportId> {
    return this.#imports.file(file, sent);
  }

  importDropped(): Promise<ImportId | null> {
    return Promise.resolve(this.#imports.dropped());
  }

  importText(text: string): Promise<ImportId> {
    try {
      return Promise.resolve(this.#imports.text(text));
    } catch (error) {
      return Promise.reject(error as Error);
    }
  }

  /** The names of the top decks in no collection that hold a card, in them or inside. */
  #looseInUse(): Set<string> {
    const places = this.#places();
    const tops = this.#decks.filter((d) => places.get(d.id)?.parent === null && places.get(d.id)?.collection === null);
    return new Set(tops.filter((d) => this.#cardsIn(subtree(places, d.id)) > 0).map((d) => d.name));
  }

  importPlan(id: ImportId, options: PlanOptions): Promise<ImportPlan> {
    try {
      const plan = this.#imports.plan(id, options, this.#collections, this.#looseInUse());
      // Joining an archived collection with cards to write restores it, as the core does.
      const joined = this.#imports.joins(id);
      const restores = plan.cards === 0 ? [] : this.#collections.filter((c) => joined.has(c.id) && this.#archivedCollections.has(c.id));
      this.#importRestores.set(id, restores);
      return Promise.resolve({ ...plan, comesBack: restores.map((c) => c.name) });
    } catch (error) {
      return Promise.reject(error as Error);
    }
  }

  importRows(id: ImportId, path: string[], from: number, count: number): Promise<CardRow[]> {
    return this.#answer(() => this.#imports.cards(id, path, from, count));
  }

  importCard(id: ImportId, path: string[], key: string): Promise<CardAs | null> {
    return this.#answer(() => this.#imports.card(id, path, key));
  }

  importNotes(id: ImportId, of: NotesOf, from: number, count: number): Promise<ImportNotes> {
    return this.#answer(() => this.#imports.notes(id, of, from, count));
  }

  importTags(id: ImportId, path: string[], card: string | null): Promise<RowTag[]> {
    return this.#answer(() => this.#imports.tags(id, path, card));
  }

  importStart(id: ImportId, version: number): Promise<void> {
    try {
      this.#imports.start(id, version);
      for (const { id: restored } of this.#importRestores.get(id) ?? []) this.#archivedCollections.delete(restored);
      return Promise.resolve();
    } catch (error) {
      return Promise.reject(error as Error);
    }
  }

  /** The collections now holding `decks`, each once, none for no collection; those deleted are left out. */
  homesOf(decks: Iterable<string>): IntoCollection[] {
    const places = this.#places();
    const homes = new Set([...decks].flatMap((deck) => places.get(deck)?.collection ?? (places.has(deck) ? [null] : [])));
    return [...homes].map((home) => ({ id: home, name: this.#collections.find((c) => c.id === home)?.name ?? null }));
  }

  importProgress(id: ImportId): Promise<ImportRun> {
    return this.#imports.progress(id, this);
  }

  importStop(id: ImportId): Promise<void> {
    this.#imports.stop(id);
    return Promise.resolve();
  }

  importForget(id: ImportId): Promise<void> {
    this.#imports.forget(id);
    return Promise.resolve();
  }

  onChangedElsewhere(listener: () => void): () => void {
    this.#elsewhere.add(listener);
    return () => this.#elsewhere.delete(listener);
  }

  /** Tests: listing backups, libraries and rewind points, and counting unused images, fail for now. */
  syncListsFail(on: boolean): void {
    this.#syncListsFail = on;
  }

  /** Tests: each restore fails: a backup that doesn't read whole, or for any other reason. */
  restoresFail(kind: "unreadable" | "failed" | null): void {
    this.#restoresFail = kind;
  }

  /** Tests: opening a library is refused with `message`, for now (`notYet`) or as a failure (`failed`), or not (`null`). */
  opensFail(message: string | null, kind: "notYet" | "failed" = "notYet"): void {
    this.#opensFail = message === null ? null : { kind, message };
  }

  /** As if another app changed the library through Connections. */
  changedElsewhere(): void {
    for (const listener of this.#elsewhere) {
      listener();
    }
  }

  onBrowseAsked(listener: (query: string, card: string | null) => void): () => void {
    this.#browseAsked.add(listener);
    return () => this.#browseAsked.delete(listener);
  }

  /** For tests: another app starts listening on `port`. */
  takePort(port: number): void {
    this.#takenPorts.add(port);
  }

  /** For tests: as if another app asked Kata to show `card`, or `query` in Browse. */
  browseAsked(query: string, card: string | null = null): void {
    for (const listener of this.#browseAsked) listener(query, card);
  }

  connections(): Promise<Connections | null> {
    return this.#answer(() => ({ ...this.#connections, allowed: [...this.#connections.allowed] }));
  }

  setConnections(on: boolean, port: number, allowed: string[]): Promise<Connections> {
    if (this.#writeDelay > 0) {
      const ms = this.#writeDelay;
      return new Promise((resolve) => setTimeout(resolve, ms)).then(() => this.#setConnections(on, port, allowed));
    }
    return this.#setConnections(on, port, allowed);
  }

  #setConnections(on: boolean, port: number, allowed: string[]): Promise<Connections> {
    return this.#answer(() => {
      if (!Number.isInteger(port) || port < 1024 || port > 65_535) {
        throw new CoreError({ kind: "badInput", message: `Port ${String(port)} is kept for the system; choose one from 1024 to 65535.` });
      }
      const kept: string[] = [];
      for (const address of allowed.map((a) => a.trim())) {
        if (!/^[a-z][a-z0-9+.-]*:\/\/[^/\s:]+(:\d+)?$/i.test(address) || address.length > 200) {
          throw new CoreError({ kind: "badInput", message: `${address} isn't a web address like https://example.com.` });
        }
        if (!kept.includes(address)) kept.push(address);
      }
      const state = !on ? "off" : this.#takenPorts.has(port) ? "portInUse" : "listening";
      this.#connections = { ...this.#connections, on, port, allowed: kept, state };
      return { ...this.#connections, allowed: [...kept] };
    });
  }

  newConnectionsKey(): Promise<Connections> {
    return this.#answer(() => {
      this.#keys += 1;
      const key = Array.from({ length: 64 }, (_, i) => ((i * 7 + this.#keys * 13) % 16).toString(16)).join("");
      this.#connections = { ...this.#connections, key };
      return { ...this.#connections };
    });
  }

  installCli(): Promise<Installed> {
    return this.#answer(() => {
      this.#connections = { ...this.#connections, installed: true };
      return { kind: "installed", path: this.#connections.command ?? "" } as const;
    });
  }

  draftCounts(): Promise<DraftCounts> {
    return this.#answer(() => ({ drafts: this.#drafts.size, suggestions: [...this.#cardsById.values()].filter((c) => c.suggestion).length }));
  }

  draftIds(): Promise<string[]> {
    return this.#answer(() => this.#waiting().map((c) => c.id));
  }

  draftCards(ids: string[]): Promise<DraftCard[]> {
    return this.#answer(() => {
      if (ids.length > 100) throw new CoreError({ kind: "badInput", message: "at most 100 drafts at once" });
      const shown: DraftCard[] = [];
      for (const cardId of ids) {
        parsedId(cardId);
        const card = this.#drafts.get(cardId) ?? this.#cardsById.get(cardId);
        if (!card || (!card.draft && !card.suggestion)) continue;
        const change = card.suggestion;
        shown.push({
          id: card.id,
          deck: card.deck,
          kind: card.kind,
          ...fieldsHtml(card),
          choicesHtml: card.choices.map(html),
          tags: card.tags ?? [],
          version: version(card),
          draft: card.draft ?? null,
          suggestion: change
            ? {
                frontHtml: change.front === null ? null : html(change.front),
                backHtml: change.back === null ? null : html(change.back),
                extraHtml: change.extra === null ? null : html(change.extra),
                tags: change.tags,
                note: change.note,
              }
            : null,
        });
      }
      return shown;
    });
  }

  keepCards(ids: string[], shown: Record<string, string>): Promise<KeepCounts> {
    return this.#answer(() => {
      ids.forEach(parsedId);
      this.#writable();
      return this.keepDrafts(ids, shown);
    });
  }

  discardCards(ids: string[], shown: Record<string, string>): Promise<KeepCounts> {
    return this.#answer(() => {
      ids.forEach(parsedId);
      this.#writable();
      return this.discardDrafts(ids, shown);
    });
  }

  /** Drafts and cards with a suggested change, by deck as Home lists them, then oldest first. */
  #waiting(): FakeCard[] {
    const order = new Map(this.#decks.map((d, i) => [d.id, i]));
    const waiting = [...this.#drafts.values(), ...[...this.#cardsById.values()].filter((c) => c.suggestion)];
    return waiting.sort((a, b) => (order.get(a.deck) ?? 0) - (order.get(b.deck) ?? 0) || a.added - b.added || a.id.localeCompare(b.id));
  }

  mediaText(name: string): Promise<string> {
    try {
      return Promise.resolve(this.#imports.mediaText(name));
    } catch (error) {
      return Promise.reject(error as Error);
    }
  }

  /** Sync as the stand-in has it: off until a folder is chosen, then synced at once. */
  #sync: SyncStatus = {
    folder: null,
    state: { kind: "off" },
    line: SYNC_OFF,
    lastOkMs: null,
    broughtMs: null,
    waiting: 0,
    asking: 0,
    unread: false,
    clockDoubt: null,
    offlineNote: false,
    clockAhead: null,
  };

  #synced(): void {
    this.#sync = { ...this.#sync, state: { kind: "synced" }, line: syncLine({ kind: "synced" }, Date.now(), Date.now()), lastOkMs: Date.now() };
  }

  #rewindDelay = 0;
  #rewinding: RewindProgress | null = null;
  readonly #rewindsDone: RewindDone[] = [];
  #unused: UnusedImages = { count: 0, bytes: 0 };
  #exportCancelled = false;
  #exports = 0;
  readonly #libraries = new FakeLibraries();
  /** A folder or this device only has been chosen (decision 70). */
  #syncChosen: boolean;
  #pickerCancels = false;
  #icloudOff = false;
  #choicesNotKept = false;

  syncStatus(): Promise<SyncStatus> {
    // The line is as of when it is asked for, as the app's is.
    return Promise.resolve({ ...this.#sync, line: syncLine(this.#sync.state, this.#sync.lastOkMs, Date.now()) });
  }

  syncChoose(): Promise<SyncStatus> {
    if (this.#choicesNotKept) return Promise.reject(new Error("the sync choice couldn't be kept"));
    if (this.#pickerCancels) return this.syncStatus();
    this.#syncChosen = true;
    this.#sync = { ...this.#sync, folder: "Dropbox › Kata", broughtMs: null, unread: false };
    this.#synced();
    return this.syncStatus();
  }

  syncIcloud(): Promise<SyncStatus | null> {
    if (this.#icloudOff) return Promise.resolve(null);
    if (this.#choicesNotKept) return Promise.reject(new Error("the sync choice couldn't be kept"));
    // On the iPhone, iCloud Drive is chosen in Files' picker too.
    if (this.#pickerCancels) return this.syncStatus();
    this.#syncChosen = true;
    this.#sync = { ...this.#sync, folder: "iCloud Drive › Kata", broughtMs: null, unread: false };
    this.#synced();
    return this.syncStatus();
  }

  firstLaunch(): Promise<boolean> {
    return this.#answer(() => !this.#syncChosen && this.#decks.length === 0 && this.#collections.length === 0);
  }

  syncDeviceOnly(): Promise<SyncStatus> {
    if (this.#choicesNotKept) return Promise.reject(new Error("the sync choice couldn't be kept"));
    this.#syncChosen = true;
    this.#sync = { ...this.#sync, folder: null, state: { kind: "off" }, line: SYNC_OFF, lastOkMs: null, broughtMs: null, unread: false };
    return this.syncStatus();
  }

  /** Tests: the folder picker cancelled, as the person closing it would. */
  cancelPicker(cancel: boolean): void {
    this.#pickerCancels = cancel;
  }

  /** Tests: sync choices can't be saved, as a data folder that can't be written; sync stays as it was. */
  choicesNotKept(on: boolean): void {
    this.#choicesNotKept = on;
  }

  /** Tests: iCloud Drive turned off on this device. */
  icloudOff(off: boolean): void {
    this.#icloudOff = off;
  }

  syncNow(): Promise<void> {
    if (this.#sync.folder !== null) this.#synced();
    return Promise.resolve();
  }

  syncUseFolder(): Promise<void> {
    if (this.#choicesNotKept) return Promise.reject(new Error("the sync folder couldn't be used"));
    return this.syncNow();
  }

  /** Tests: a file dropped on the window, named `name`; text files carry `text`. */
  dropFile(name: string, text: string | null = null): ImportId {
    return this.#imports.drop(name, text);
  }

  /** Tests: `text` was written in the field `at` of a package's card kept by `key`, where it was made. */
  mendCard(key: string, at: number, text: string): void {
    this.#imports.mend(key, at, text);
  }

  /** Tests: imports write `batches` and then wait, until `resumeImport`. */
  pauseImportAfter(batches: number): void {
    this.#imports.pauseAfter(batches);
  }

  resumeImport(): void {
    this.#imports.resume();
  }

  /** No computer to run rustfmt on, as on a phone or the web. */
  rustfmt(): Promise<RustfmtOutcome> {
    return Promise.resolve({ kind: "missing" });
  }

  previewCard(card: CardInput): Promise<CardPreview> {
    return this.#answer(() => {
      checkCard(card);
      return { ...fieldsHtml(card), choicesHtml: card.choices.map(html) };
    });
  }

  /** For tests: add a new card to a deck, as another device would; its id. */
  addCard(deckId: string, kind: CardKind, front: string, back: string): string {
    this.#beforeWrite();
    const list = this.#cards.get(deckId);
    if (!list) {
      throw new Error("no such deck");
    }
    const card = this.#madeCard(deckId, kind, front, back);
    list.push(card);
    this.#cardsById.set(card.id, card);
    return card.id;
  }

  /** For tests: add a card as an assistant's draft. It waits apart from the deck's cards, so nothing studies or counts it, until kept. */
  addDraftCard(deckId: string, kind: CardKind, front: string, back: string, note: DraftNote): string {
    if (!this.#cards.has(deckId)) {
      throw new Error("no such deck");
    }
    const card = this.#madeCard(deckId, kind, front, back);
    card.draft = note;
    this.#drafts.set(card.id, card);
    return card.id;
  }

  /** For tests: an assistant suggests a change to a card. */
  suggestChange(cardId: string, change: Suggestion): void {
    const card = this.#cardsById.get(cardId) ?? this.#drafts.get(cardId);
    if (!card) throw new Error(`no card ${cardId}`);
    card.suggestion = change;
  }

  /** For tests: keep drafts (they join their decks) and suggested changes (their fields replace the card's). */
  keepDrafts(ids: string[], shown: Record<string, string> = {}): KeepCounts {
    const counts: KeepCounts = { drafts: 0, suggestions: 0, gone: 0 };
    for (const cardId of new Set(ids)) {
      const draft = this.#drafts.get(cardId);
      const card = draft ?? this.#cardsById.get(cardId);
      if (!card) {
        counts.gone += 1;
        continue;
      }
      // Nothing waits on it now (kept or discarded meanwhile): passed over.
      if (!draft && !card.suggestion) continue;
      if (changedSince(card, shown)) {
        counts.changed = (counts.changed ?? 0) + 1;
        continue;
      }
      if (draft) {
        counts.drafts += 1;
        this.#drafts.delete(cardId);
        delete draft.draft;
        // In id order, as every deck's list is kept.
        const list = this.#cards.get(draft.deck) ?? [];
        list.splice(firstAfter(list, draft.id), 0, draft);
        this.#cards.set(draft.deck, list);
        this.#cardsById.set(draft.id, draft);
      }
      const change = card.suggestion;
      if (change) {
        counts.suggestions += 1;
        delete card.suggestion;
        // As an edit, so prompts, stamps and search follow the new text.
        this.#set(card, {
          ...(change.front === null ? {} : { front: change.front }),
          ...(change.back === null ? {} : { back: change.back }),
          ...(change.extra === null ? {} : { extra: change.extra }),
          ...(change.tags === null ? {} : { tags: change.tags }),
        });
      }
    }
    return counts;
  }

  /** For tests: discard drafts (one entry in Recently deleted) and suggested changes. */
  discardDrafts(ids: string[], shown: Record<string, string> = {}): KeepCounts {
    const counts: KeepCounts = { drafts: 0, suggestions: 0, gone: 0 };
    const gone: FakeCard[] = [];
    for (const cardId of new Set(ids)) {
      const draft = this.#drafts.get(cardId);
      const card = this.#cardsById.get(cardId);
      const either = draft ?? card;
      if (card && !draft && !card.suggestion) {
        // Nothing waits on it now (kept or discarded meanwhile): passed over.
      } else if (either && changedSince(either, shown)) {
        counts.changed = (counts.changed ?? 0) + 1;
      } else if (draft) {
        counts.drafts += 1;
        this.#drafts.delete(cardId);
        gone.push(draft);
      } else if (card?.suggestion) {
        counts.suggestions += 1;
        delete card.suggestion;
      } else if (!card) {
        counts.gone += 1;
      }
    }
    // Listed under the smallest id, as the core lists them.
    const first = gone.sort((a, b) => (a.id < b.id ? -1 : 1))[0];
    if (first) {
      this.#bin.push({ what: { kind: "card", id: first.id }, at: Date.now(), name: firstLine(listedFront(first)), decks: [], cards: gone, members: [] });
    }
    return counts;
  }

  #deckName(id: string): string | null {
    return [...this.#decks, ...this.#bin.flatMap((b) => b.decks)].find((d) => d.id === id)?.name ?? null;
  }

  #madeCard(deckId: string, kind: CardKind, front: string, back: string): FakeCard {
    this.#made += 1;
    const card: FakeCard = {
      id: id(6, this.#made),
      deck: deckId,
      kind,
      front,
      back,
      extra: "",
      choices: [],
      changed: UNCHANGED,
      progress: "new",
      prompts: schedules(kind, front, "new", false, 0, Date.now()),
      folded: searched({ kind, front, back, extra: "" }),
      added: Date.now(),
    };
    return card;
  }

  /** For tests: each answer recorded and not undone, oldest first. */
  answers(): { card: string; key: string; grade: Grade; mode: StudyMode }[] {
    return [...this.#reviews.values()].filter((r) => r.live).map(({ card, key, grade, mode }) => ({ card, key, grade, mode }));
  }

  /** For tests: the card as stored now, without waiting for queued writes. */
  stored(cardId: string): EditableCard | null {
    const card = this.#cardsById.get(cardId);
    return card ? editable(card) : null;
  }

  /** For tests: change a card's back, as another device would. */
  editBack(cardId: string, back: string): void {
    const card = this.#cardsById.get(cardId);
    if (card) {
      this.#set(card, { back });
    }
  }

  /** For tests, until a screen sets them: a deck's assessment dates (kept sorted and once; a bad one is refused) or its nice-to-learn mark. */
  setDeckCourse(deckId: string, change: { assessments?: string[]; nice?: boolean }): Promise<void> {
    this.#beforeWrite();
    return this.#write(() =>
      this.#answer(() => {
        parsedId(deckId);
        const dates = change.assessments === undefined ? undefined : sortedDates(change.assessments);
        const deck = this.#liveDeck(deckId, true);
        if (dates !== undefined) deck.assessments = dates;
        if (change.nice !== undefined) deck.nice = change.nice;
        deck.edited = Date.now();
      }),
    );
  }

  stats(asked: Day): Promise<Stats> {
    const ms = this.#statsDelay;
    const waited = ms > 0 ? new Promise<void>((resolve) => setTimeout(resolve, ms)) : Promise.resolve();
    return waited.then(() =>
      this.#afterOwnWrites(() =>
        this.#answer(() => {
          if (this.#statsFail) throw new CoreError({ kind: "failed", message: "database is locked" });
          const day = checkDay(asked);
        const source = this.#todaySource(day);
        const due = source.prompts.flatMap((p) => (p.due === null ? [] : [p.due]));
        return statsOf(
          { answers: [...this.#reviews.values()], prompts: this.#statsPrompts(), due, seenMs: answerTimes(source.answers).seenMs, dailyMinutes: this.#workload().dailyMinutes },
          day,
        );
      }),
      ),
    );
  }

  /** Every prompt every live card asks, with its live answers in time order and whether each left it strong. */
  #statsPrompts(): StatsPrompt[] {
    const answered = new Map<string, FakeReview[]>();
    for (const r of this.#reviews.values()) {
      if (!r.live) continue;
      const key = `${r.card}/${r.key}`;
      answered.set(key, [...(answered.get(key) ?? []), r]);
    }
    const prompts: StatsPrompt[] = [];
    for (const card of this.#cardsById.values()) {
      for (const [key, schedule] of card.prompts) {
        const reviews = (answered.get(`${card.id}/${key}`) ?? []).sort((a, b) => a.at - b.at);
        // An answer left its prompt as the next answer found it; the last, as it is now.
        const answers = reviews.map((r, i) => ({ at: r.at, strong: (reviews[i + 1]?.before ?? schedule).strong }));
        const before = reviews[0]?.before ?? schedule;
        prompts.push({ card: card.id, answers, drawnStrong: before.strong ? { since: before.last ?? card.added } : null });
      }
    }
    return prompts;
  }

  workload(): Promise<Workload> {
    return this.#afterOwnWrites(() =>
      this.#answer(() => {
        if (this.#workloadFails) throw new CoreError({ kind: "failed", message: "the settings can't be read" });
        return this.#workload();
      }),
    );
  }

  setSetting(name: string, value: string): Promise<void> {
    this.#beforeWrite();
    return this.#write(() =>
      this.#answer(() => {
        this.#settings.set(name, normalisedSetting(name, value));
      }),
    );
  }

  /** `act` after the write delay tests set, if any. */
  #write(act: () => Promise<void>): Promise<void> {
    if (this.#writeDelay > 0) {
      const ms = this.#writeDelay;
      return new Promise((resolve) => setTimeout(resolve, ms)).then(act);
    }
    return act();
  }

  /** For tests: an answer from another device, given at `at`, that took `durationMs`. */
  answerElsewhere(prompt: PromptRef, grade: Grade, durationMs: number, at: number): void {
    this.#beforeWrite();
    this.#reviewNow(prompt, grade, "flip", durationMs, at);
  }

  /**
   * For tests, until the import screens use it: basic cards from a file into
   * `deckId`, each with its answers, as the core's import writes them. An
   * answer given twice comes in once; those dated after `startedMs` move back
   * to it, a millisecond apart, in their own order. Returns the new cards.
   */
  importCards(deckId: string, cards: { answers: { key: string; grade: Grade; at: number }[] }[], startedMs: number): string[] {
    this.#beforeWrite();
    const made: string[] = [];
    const answers: { card: string; key: string; grade: Grade; at: number }[] = [];
    for (const c of cards) {
      const id = this.addCard(deckId, "basic", `Q${String(made.length)}`, `a${String(made.length)}`);
      made.push(id);
      const seen = new Set<string>();
      for (const a of c.answers) {
        if (seen.has(`${a.key}@${String(a.at)}`)) continue;
        seen.add(`${a.key}@${String(a.at)}`);
        answers.push({ card: id, ...a });
      }
    }
    // A stable sort: answers at one time keep the file's order.
    answers.sort((a, b) => a.at - b.at);
    let moved = 0;
    for (const a of answers) {
      const at = a.at > startedMs ? startedMs + moved++ : a.at;
      this.#reviewNow({ card: a.card, key: a.key }, a.grade, "flip", 10_000, at);
    }
    return made;
  }

  /** Before a write: Rewind keeps the hour the last write was in, if this one is in a later one. */
  #beforeWrite(): void {
    this.#rewinds.writing(Date.now());
  }

  #captured(): FakeState {
    return structuredClone({
      decks: this.#decks,
      collections: this.#collections,
      archivedCollections: this.#archivedCollections,
      treeKeys: this.#treeKeys,
      bin: this.#bin,
      moves: this.#moves,
      cards: this.#cards,
      reviews: this.#reviews,
      history: this.#history,
      settings: this.#settings,
      lastFronts: this.#lastFronts,
      lastDecks: this.#lastDecks,
      drafts: this.#drafts,
    });
  }

  #restore(state: FakeState): void {
    const before = new Map([...this.#cardsById, ...this.#drafts]);
    this.#decks.splice(0, this.#decks.length, ...state.decks);
    this.#collections.splice(0, this.#collections.length, ...state.collections);
    refill(this.#archivedCollections, state.archivedCollections);
    this.#treeKeys = state.treeKeys;
    this.#bin.splice(0, this.#bin.length, ...state.bin);
    this.#moves = state.moves;
    refill(this.#cards, state.cards);
    this.#cardsById.clear();
    for (const card of [...state.cards.values()].flat()) this.#cardsById.set(card.id, card);
    refill(this.#reviews, state.reviews);
    refill(this.#history, state.history);
    refill(this.#settings, state.settings);
    refill(this.#lastFronts, state.lastFronts);
    refill(this.#lastDecks, state.lastDecks);
    refill(this.#drafts, state.drafts);
    // Seen stamps only move on: each field the rewind set back is stamped
    // anew, so an editor open before the rewind sees a change.
    this.#changes += 1;
    for (const card of [...this.#cardsById.values(), ...this.#drafts.values()]) {
      const was = before.get(card.id);
      card.changed = was ? changedNow(was.changed, differing(card, was), this.#changes) : STAMPED.map(() => this.#changes);
    }
  }

  /** Hours with writes, newest first. */
  rewindPoints(): Promise<FakePoint[]> {
    if (this.#syncListsFail) return Promise.reject(new Error("the points couldn't be read"));
    return Promise.resolve(this.#rewinds.points());
  }

  #pointState(key: string): FakeState | "now" {
    const state = this.#rewinds.at(key);
    if (state === undefined) throw new CoreError({ kind: "badInput", message: `not a rewind point: ${key}` });
    return state;
  }

  /** The library's state reduced to what a preview counts. */
  #counted(state: FakeState): Counted {
    const things = new Map<string, string>();
    for (const c of state.collections) things.set(c.id, JSON.stringify(c));
    for (const d of state.decks) things.set(d.id, JSON.stringify(d));
    // A card's own fields, as the core sets them back: not what its answers
    // made of its schedule, nor its stamps.
    const fields = (card: FakeCard) => {
      const own: Partial<FakeCard> = { ...card };
      delete own.changed;
      delete own.progress;
      delete own.prompts;
      delete own.folded;
      return JSON.stringify(own);
    };
    for (const card of [...state.cards.values()].flat()) things.set(card.id, fields(card));
    for (const draft of state.drafts.values()) things.set(draft.id, fields(draft));
    const answers = new Map([...state.reviews].filter(([, r]) => r.live).map(([id, r]) => [id, r.card]));
    return { things, answers, settings: state.settings };
  }

  rewindPreview(key: string): Promise<RewindPreview> {
    try {
      const then = this.#pointState(key);
      const now = this.#captured();
      return Promise.resolve(previewOf(this.#counted(then === "now" ? now : then), this.#counted(now)));
    } catch (error) {
      return Promise.reject(error instanceof Error ? error : new Error(String(error)));
    }
  }

  /** The library as it was when `key`'s hour ended; what it was just before is kept, to undo it. */
  rewind(key: string): Promise<RewindReport> {
    // After the answers still being written, as the app's rewind waits for them.
    return this.#afterWrites(() => this.#rewindNow(key));
  }

  async #rewindNow(key: string): Promise<RewindReport> {
    const preview = await this.rewindPreview(key);
    if (this.#rewindDelay > 0) {
      this.#rewinding = { done: 0, total: preview.edits + preview.added + preview.answers };
      await new Promise((resolve) => setTimeout(resolve, this.#rewindDelay));
    }
    this.#rewinding = null;
    this.#beforeWrite();
    const state = this.#pointState(key);
    const undo = this.#rewinds.keepBeforeRewind(this.#captured());
    if (state !== "now") {
      const live = new Set([...this.#reviews].filter(([, r]) => r.live).map(([id]) => id));
      this.#restore(structuredClone(state));
      // As the core: an answer not live now (undone, or taken away by an
      // earlier rewind) on a card deleted at the point stays undone, as the
      // preview counts it (giving it back would bring its card back).
      // Newest first, so each is its prompt's latest when undone and its
      // schedule goes back exactly.
      for (const [id, r] of [...this.#reviews].reverse()) {
        if (r.live && !live.has(id) && !this.#cardsById.has(r.card) && !this.#drafts.has(r.card)) this.#forgetAnswer(id, r);
      }
    }
    this.#rewindsDone.unshift({ point: key, undo, atMs: Date.now() });
    return { set: preview.edits + preview.settings, deleted: preview.added, undone: preview.answers, restoredAnswers: preview.restoredAnswers };
  }

  rewindProgress(): Promise<RewindProgress | null> {
    return Promise.resolve(this.#rewinding);
  }

  rewinds(): Promise<RewindDone[]> {
    return Promise.resolve([...this.#rewindsDone]);
  }

  unusedMedia(): Promise<UnusedImages> {
    if (this.#syncListsFail) return Promise.reject(new Error("the images couldn't be counted"));
    const counted = { ...this.#unused };
    if (!this.#holdUnused) return Promise.resolve(counted);
    this.#holdUnused = false;
    // Counted now, answered when the test lets it go.
    return new Promise((resolve) => (this.#heldUnused = () => resolve(counted)));
  }

  /** For tests: the demo's Start again fails while `on`. */
  startAgainFails(on: boolean): void {
    this.#startAgainFails = on;
  }

  /** For tests: removing unused images fails while `on`. */
  removalsFail(on: boolean): void {
    this.#removalsFail = on;
  }

  /** For tests: hold the next count of unused images until `releaseUnused`. */
  holdUnused(): void {
    this.#holdUnused = true;
  }

  /** For tests: answer the held count, once the page has taken it in. */
  async releaseUnused(): Promise<void> {
    this.#heldUnused?.();
    this.#heldUnused = null;
    await new Promise((resolve) => setTimeout(resolve, 0));
  }

  removeUnused(): Promise<number> {
    if (this.#removalsFail) return Promise.reject(new Error("the images couldn't be removed"));
    const freed = this.#unused.bytes;
    this.#unused = { count: 0, bytes: 0 };
    return Promise.resolve(freed);
  }

  exportLibrary(): Promise<string | null> {
    if (this.#exportCancelled) return Promise.resolve(null);
    this.#exports += 1;
    return Promise.resolve("Kata export.jsonl");
  }

  backups(): Promise<BackupInfo[]> {
    if (this.#syncListsFail) return Promise.reject(new Error("the backups couldn't be listed"));
    return Promise.resolve(this.#libraries.backups());
  }

  restoreBackup(id: string): Promise<RestoredLibrary> {
    if (this.#restoresFail) return Promise.reject(new CoreError({ kind: this.#restoresFail, message: "the backup couldn't be restored" }));
    try {
      return Promise.resolve(this.#libraries.restore(id));
    } catch (error) {
      return Promise.reject(error instanceof Error ? error : new Error(String(error)));
    }
  }

  libraries(): Promise<LibraryInfo[]> {
    if (this.#syncListsFail) return Promise.reject(new Error("the libraries couldn't be listed"));
    return Promise.resolve(this.#libraries.list());
  }

  openLibrary(id: string): Promise<void> {
    if (this.#opensFail !== null) return Promise.reject(new CoreError({ kind: this.#opensFail.kind, message: this.#opensFail.message }));
    try {
      this.#libraries.open(id);
      return Promise.resolve();
    } catch (error) {
      return Promise.reject(error instanceof Error ? error : new Error(String(error)));
    }
  }

  /** Tests: the daily backups there are, newest first. */
  setBackups(backups: BackupInfo[]): void {
    this.#libraries.setBackups(backups);
  }

  /** Tests: each rewind takes `ms`, showing its progress meanwhile. */
  slowRewind(ms: number): void {
    this.#rewindDelay = ms;
  }

  /** Tests: images no card uses on this device. */
  setUnusedImages(count: number, bytes: number): void {
    this.#unused = { count, bytes };
  }

  /** Tests: the save panel is cancelled, or not. */
  cancelExport(cancel: boolean): void {
    this.#exportCancelled = cancel;
  }

  /** Tests: how many exports were saved. */
  exports(): number {
    return this.#exports;
  }

  /** Tests: sync in `state`, with any more of its status, in words as the app gives them. */
  setSync(state: SyncState, more: Partial<SyncStatus> = {}): void {
    const next = { ...this.#sync, folder: this.#sync.folder ?? "Dropbox › Kata", ...more, state };
    this.#sync = { ...next, line: syncLine(state, next.lastOkMs, Date.now()) };
  }

  /** For tests, until a screen sets it: mark a card nice to learn, or not, as an edit elsewhere would. */
  markNice(cardId: string, value: boolean): void {
    this.#beforeWrite();
    const card = this.#cardsById.get(cardId);
    if (!card) throw new Error(`no card ${cardId}`);
    // The mark is one of the fields an edit's stamp covers.
    if (Boolean(card.nice) !== value) {
      this.#changes += 1;
      card.changed = changedNow(card.changed, ["nice"], this.#changes);
      card.edited = Date.now();
    }
    card.nice = value;
  }

    /** For tests: make reading the deck and collection lists fail, or work again. */
  failLists(fail: boolean): void {
    this.#listsFail = fail;
  }

  #listsReadable(): void {
    if (this.#listsFail) {
      throw new CoreError({ kind: "failed", message: "database is locked" });
    }
  }

  /** For tests: make answers, card changes and archiving fail to save (as a locked library would), or save again. */
  failWrites(fail: boolean): void {
    this.#writesFail = fail;
  }

  /** For tests: make counting what deleting a deck takes fail, or work again. */
  failDeleteCounts(fail: boolean): void {
    this.#deleteCountsFail = fail;
  }

  /** For tests: make each answer, each Add, each image, each deck move, each archive and each deck language take `ms` to save (or fail to). */
  slowWrites(ms: number): void {
    this.#writeDelay = ms;
  }

  /** For tests: make each typed answer take `ms` to check. */
  slowChecks(ms: number): void {
    this.#checkDelay = ms;
  }

  /** For tests: make each study page take `ms` to read. */
  /** For tests: make Stats take `ms` to answer. */
  slowStats(ms: number): void {
    this.#statsDelay = ms;
  }

  /** For tests: make Stats fail to read, or read again. */
  failStats(fail: boolean): void {
    this.#statsFail = fail;
  }

  slowStudies(ms: number): void {
    this.#studyDelay = ms;
  }

  /** For tests: suspend a card, as another device would. */
  suspendElsewhere(cardId: string): void {
    this.#beforeWrite();
    const card = this.#cardsById.get(cardId);
    if (card) {
      card.suspended = true;
      card.edited = Date.now();
    }
  }

  /** For tests: make the workload settings fail to read, or read again. */
  failWorkloadReads(fail: boolean): void {
    this.#workloadFails = fail;
  }

  /** For tests: make a session's later pages fail to read, or read again. */
  failReads(fail: boolean): void {
    this.#readsFail = fail;
  }

  /** For tests: delete a card, as another device would. */
  deleteCard(cardId: string): void {
    this.#beforeWrite();
    const card = this.#cardsById.get(cardId);
    if (!card) {
      return;
    }
    this.#cardsById.delete(cardId);
    this.#lastFronts.set(cardId, card.front);
    this.#lastDecks.set(cardId, card.deck);
    const list = this.#cards.get(card.deck) ?? [];
    list.splice(list.indexOf(card), 1);
    this.#bin.push({ what: { kind: "card", id: cardId }, at: Date.now(), name: firstLine(listedFront(card)), decks: [], cards: [card], members: [] });
  }

  /** For tests: a deck's id by its name. */
  deckNamed(name: string): string | undefined {
    return this.#decks.find((d) => d.name === name)?.id;
  }

  /** For tests: delete a deck and its cards, as another device would. */
  deleteDeck(deckId: string): void {
    this.#beforeWrite();
    const deck = this.#decks.find((d) => d.id === deckId);
    if (deck) {
      this.#take([deckId], { kind: "deck", id: deckId }, deck.name);
    }
  }

  /** Change a card's deck, kind or text as an edit does: only what differs, as one change. */
  #set(card: FakeCard, edit: CardEdit): void {
    const next = {
      deck: edit.deck ?? card.deck,
      kind: edit.kind ?? card.kind,
      front: edit.front ?? card.front,
      back: edit.back ?? card.back,
      extra: edit.extra ?? card.extra,
      choices: edit.choices ?? card.choices,
      nice: edit.nice ?? Boolean(card.nice),
      tags: edit.tags ?? card.tags ?? [],
    };
    if (differing(next, card).length === 0) {
      return;
    }
    if (next.deck !== card.deck) {
      const from = this.#cards.get(card.deck) ?? [];
      from.splice(from.indexOf(card), 1);
      const to = this.#cards.get(next.deck) ?? [];
      to.splice(firstAfter(to, card.id), 0, card);
    }
    // A prompt still asked keeps its schedule; a new one starts new.
    const prompts = new Map<string, PromptSchedule>();
    for (const key of keysOf(next.kind, next.front)) {
      prompts.set(key, card.prompts.get(key) ?? card.rested?.get(key) ?? { due: null, last: null, reps: 0, strong: false });
    }
    card.rested = new Map([...(card.rested ?? []), ...card.prompts].filter(([key]) => !prompts.has(key)));
    this.#changes += 1;
    Object.assign(card, next, { choices: [...next.choices], tags: [...next.tags], prompts, edited: Date.now(), changed: changedNow(card.changed, differing(next, card), this.#changes), folded: searched(next) });
    card.progress = progressNow(card);
  }

  #workload(): Workload {
    return workloadOf(this.#settings);
  }

  /** What today's view reads: every prompt that can be studied, every answer. */
  #todaySource(day: ZonedDay): TodaySource {
    const decks = new Map(this.#decks.map((d) => [d.id, d]));
    const hidden = this.#hidden();
    const prompts: TodaySource["prompts"][number][] = [];
    for (const card of this.#cardsById.values()) {
      const deck = decks.get(card.deck);
      if (card.suspended || !deck || hidden.has(deck.id)) continue;
      let ord = 0;
      for (const [key, schedule] of card.prompts) {
        prompts.push({ card: card.id, key, ord, deck: card.deck, due: schedule.due, last: schedule.last, reps: schedule.reps, added: card.added, nice: Boolean(card.nice) || deck.nice });
        ord += 1;
      }
    }
    const deckOf = (card: string) => this.#cardsById.get(card)?.deck ?? this.#lastDecks.get(card) ?? null;
    const seeded = this.#seeded();
    const answers = [...this.#reviews.values()].map((r) => ({
      card: r.card,
      key: r.key,
      at: r.at,
      durationMs: r.durationMs,
      again: r.grade === "again",
      live: r.live,
      deck: deckOf(r.card),
      seeded: seeded.has(`${r.card}/${r.key}`),
    }));
    const places = this.#places();
    const assessments = inheritedDates(new Map(this.#decks.map((d) => [d.id, d.assessments])), places);
    const inside = (deck: string, top: string) => {
      for (let at: string | null = deck, steps = 0; at !== null && steps <= places.size; at = places.get(at)?.parent ?? null, steps += 1) {
        if (at === top) return true;
      }
      return false;
    };
    return { prompts, answers, assessments, inside, begun: this.#begun(day), workload: this.#workload() };
  }

  /** `prompt` as Flip asks it. */
  #flipPrompt(prompt: PromptRef): StudyPrompt {
    const card = this.#cardsById.get(prompt.card);
    const asked = card ? cardPrompts(this.#source([card], null), card, "flip", []).find((p) => p.view.prompt.key === prompt.key) : undefined;
    if (!asked) throw gone();
    return asked;
  }

  /** What a session reads, over `cards`, on `day` (or with every card begun before, for `null`). */
  #source(cards: readonly FakeCard[], day: ZonedDay | null): StudySource {
    return {
      cards,
      begun: day === null ? new Set() : this.#begun(day),
      newPerDay: this.#workload().newPerDay,
      now: Date.now(),
      state: (card: { id: string }) => {
        const found = this.#cardsById.get(card.id);
        return found ? this.#state(found) : "new";
      },
      html: (card) => ({ ...fieldsHtml(card), choicesHtml: card.choices.map(html) }),
    };
  }

  /** Due wins; then new until a prompt is reviewed; then how far along. */
  #state(card: FakeCard, archived = false, now = Date.now()): CardState {
    // A card suspended or in an archived deck is never due: it is where its progress says, as in the core.
    if (!card.suspended && !archived && [...card.prompts.values()].some((s) => s.due !== null && s.due <= now)) {
      return "due";
    }
    return progressOf(card);
  }

  /** Of `cards`, the oldest `slots` that need one of the day's slots, less any due (they count as due). */
  #slotted(cards: readonly FakeCard[], begun: ReadonlySet<string>, slots: number): FakeCard[] {
    const needing = cards.filter((c) => hasNew(c) && !begun.has(c.id)).sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
    return needing.slice(0, slots).filter((c) => this.#state(c) !== "due");
  }

  #summary(deck: FakeDeck, day: { day: ZonedDay; begun: ReadonlySet<string>; slots: number; taken: ReadonlyMap<string, number> }, place: Place | undefined, studied: ReadonlyMap<string, number>): DeckSummary {
    const all = this.#cards.get(deck.id) ?? [];
    // Counts leave suspended cards out; the total keeps them.
    const cards = all.filter((c) => !c.suspended);
    // An archived deck offers nothing to study, as the core's counts take
    // only prompts that can be studied; what it holds still counts.
    const askable = place?.hidden ? [] : cards;
    const { day: today, begun } = day;
    const now = Date.now();
    const count = (keep: (c: FakeCard) => boolean) => cards.filter(keep).length;
    const prompts = (keep: (s: Schedule) => boolean) => askable.reduce((sum, c) => sum + [...c.prompts.values()].filter(keep).length, 0);
    let reviewedToday = deck.reviewedToday;
    for (const r of this.#reviews.values()) {
      reviewedToday += r.live && r.deck === deck.id && r.at >= today.start && r.at < today.end ? 1 : 0;
    }
    let lastStudied: number | null = null;
    let changed = deck.edited ?? 0;
    for (const c of all) {
      const at = studied.get(c.id);
      if (at !== undefined && (lastStudied === null || at > lastStudied)) lastStudied = at;
      changed = Math.max(changed, c.edited ?? c.added);
    }
    const due = prompts((s) => s.due !== null && s.due <= now);
    // A resting deck's next review: its soonest prompt, once none is due.
    let soonest: number | null = null;
    for (const c of askable) {
      for (const s of c.prompts.values()) {
        if (s.due !== null && (soonest === null || s.due < soonest)) soonest = s.due;
      }
    }
    return {
      id: deck.id,
      name: deck.name,
      collection: place ? place.collection : deck.collection,
      parent: place?.parent ?? null,
      archived: deck.archived,
      hidden: place?.hidden ?? false,
      lastStudied,
      changed,
      nextDue: due === 0 ? soonest : null,
      due,
      dueCards: askable.filter((c) => this.#state(c) === "due").length,
      new: prompts((s) => s.due === null),
      total: all.length,
      mastered: count((c) => progressOf(c) === "mastered"),
      learning: count((c) => progressOf(c) === "learning"),
      unreviewed: count((c) => progressOf(c) === "new"),
      reviewedToday,
      newCards: this.#slotted(askable, begun, day.slots).length,
      startedCards: askable.filter((c) => hasNew(c) && begun.has(c.id) && this.#state(c) !== "due").length,
      newTaken: day.taken.get(deck.id) ?? 0,
      // Its own count; the deck list works out a tree's.
      treeNewCards: this.#slotted(askable, begun, day.slots).length,
      newLeft: day.slots,
      codeLanguage: deck.codeLanguage,
      assessments: [...deck.assessments],
      nice: deck.nice,
    };
  }

  /** When each card was last answered, an answer undone aside. */
  #lastStudied(): Map<string, number> {
    const at = new Map<string, number>();
    for (const r of this.#reviews.values()) {
      if (r.live && r.at > (at.get(r.card) ?? -Infinity)) at.set(r.card, r.at);
    }
    return at;
  }

  /** Live cards in `scope` that can be studied: not suspended, in no hidden deck. A deck takes in every deck inside it. */
  #inScope(scope: Scope): FakeCard[] {
    const cards = scope.kind === "all" ? this.#cardsById.values() : subtree(this.#places(), parsedId(scope.deck)).flatMap((d) => this.#cards.get(d) ?? []);
    const hidden = this.#hidden();
    return [...cards].filter((c) => !c.suspended && !hidden.has(c.deck));
  }

  /** Where each deck sits (decisions 115, 116 and 118), as the core works it out. */
  #places(): Map<string, Place> {
    return placeDecks(this.#decks, this.#archivedCollections);
  }

  /** Decks that are archived, under an archived deck, or in an archived collection. */
  #hidden(): Set<string> {
    return new Set([...this.#places()].filter(([, p]) => p.hidden).map(([deck]) => deck));
  }

  /**
   * Prompts reviewed before the library was made, as `card/key`: the very
   * first answer here, undone or not, found a last review.
   */
  #seeded(): Set<string> {
    const earliest = new Map<string, { at: number; seeded: boolean }>();
    for (const r of this.#reviews.values()) {
      const key = `${r.card}/${r.key}`;
      if (r.at < (earliest.get(key)?.at ?? Infinity)) earliest.set(key, { at: r.at, seeded: r.before.last !== null });
    }
    return new Set([...earliest].filter(([, p]) => p.seeded).map(([key]) => key));
  }

  /**
   * Cards with a prompt whose first answer not undone came on `day`.
   * A prompt reviewed before the library was made was begun then, not today.
   */
  #begun(day: ZonedDay): Set<string> {
    const seeded = this.#seeded();
    const liveAt = new Map<string, { card: string; at: number }>();
    for (const r of this.#reviews.values()) {
      const key = `${r.card}/${r.key}`;
      if (r.live && !seeded.has(key) && r.at < (liveAt.get(key)?.at ?? Infinity)) liveAt.set(key, { card: r.card, at: r.at });
    }
    return new Set([...liveAt.values()].filter((p) => p.at >= day.start && p.at < day.end).map((p) => p.card));
  }

  /** The live card and its schedule for `prompt`, checked as the core checks it. */
  #asked(prompt: PromptRef, given?: string): { card: FakeCard; key: string; schedule: PromptSchedule } {
    if (!KEY.test(prompt.key)) {
      throw badInput(`not a prompt key: ${JSON.stringify([...prompt.key].slice(0, 16).join(""))}`);
    }
    const cardId = parsedId(prompt.card);
    if (given !== undefined && [...given].length > MAX_TYPED) {
      throw badInput(`an answer is at most ${String(MAX_TYPED)} characters`);
    }
    const card = this.#cardsById.get(cardId);
    const schedule = card?.prompts.get(prompt.key);
    if (!card || !schedule) {
      throw gone();
    }
    return { card, key: prompt.key, schedule };
  }

  #sortCollections(): void {
    this.#collections.sort((a, b) => compare(sortKey(a.name), sortKey(b.name)) || compare(a.id, b.id));
  }

  /** Puts the decks in tree order (decision 120): each before what it holds, then its next sibling. */
  #sortDecks(): void {
    const places = this.#places();
    this.#treeKeys = new Map([...places].map(([deck, p]) => [deck, [...p.path].map((b) => b.toString(16).padStart(2, "0")).join("")]));
    const path = (deck: FakeDeck) => places.get(deck.id)?.path ?? new Uint8Array();
    this.#decks.sort((a, b) => compareKeys(path(a), path(b)) || compareDeckPlaces("", a.id, "", b.id));
  }

  /** The live deck; one deleted is `gone` to the commands that name or use a deck (`named`), `failed` elsewhere, as in the core. */
  #liveDeck(text: string, named = false): FakeDeck {
    const wanted = parsedId(text);
    const deck = this.#decks.find((d) => d.id === wanted);
    if (!deck) {
      throw named ? gone() : new CoreError({ kind: "failed", message: "no such deck" });
    }
    return deck;
  }

  /** The live collection; one deleted is `gone` to the naming commands (`named`), `failed` elsewhere. */
  #liveCollection(text: string, named = false): string {
    const wanted = parsedId(text);
    const collection = this.#collections.find((c) => c.id === wanted);
    if (!collection) {
      throw named ? gone() : new CoreError({ kind: "failed", message: "no such collection" });
    }
    return collection.id;
  }

  /** Answer as the core would: failing as opening failed, or with `make`'s value or error. */
  #writable(): void {
    if (this.#writesFail) {
      throw new CoreError({ kind: "failed", message: "database is locked" });
    }
  }

  /** Throw as a library that couldn't be opened, or can't be read, would. */
  #usable(): void {
    if (this.#failure) {
      throw new CoreError({ kind: "openFailed", reason: this.#failure, folder: FOLDER });
    }
    if (this.#broken) {
      throw new CoreError({ kind: "failed", message: "database disk image is malformed" });
    }
  }

  /** Answer as the core would: failing as opening failed, or with `make`'s value or error. */
  #answer<T>(make: () => T): Promise<T> {
    return queued(() => {
      this.#usable();
      return make();
    });
  }

  /** As the core's reads that offer cards to answer, or open one to edit: `read` once the writes queued before it are written, and those kept last time. */
  #afterWrites<T>(read: () => Promise<T>): Promise<T> {
    if (this.#writes.empty) {
      return read();
    }
    // As the core's: never read past answers that can't be saved yet.
    return this.#writes.caughtUp().then((failed) => {
      const { answers } = this.#writes.unsaved();
      return failed !== null && answers > 0 ? Promise.reject(new CoreError({ kind: "answersWaiting", answers, elsewhere: false, unlocked: 0 })) : read();
    });
  }

  /** As the core's reads that only show the library: `read` once this session's writes queued before it are written, not waiting for those kept last time. */
  #afterOwnWrites<T>(read: () => Promise<T>): Promise<T> {
    return this.#writes.empty ? read() : this.#writes.caughtUp(false, false).then(read);
  }

  /** A direct write, after what is queued before it: refused if that still can't be written. */
  #writeAfterWrites<T>(write: () => Promise<T>): Promise<T> {
    if (this.#writes.empty) {
      return write();
    }
    return this.#writes.caughtUp(true).then((failed) => (failed === null ? write() : Promise.reject(new CoreError({ kind: "failed", message: failed }))));
  }
}
