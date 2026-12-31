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
  /** `null` when the deck is in no collection. Inside another deck, its top deck's collection. */
  collection: string | null;
  /** The deck it sits inside, `null` at the top (decision 112). */
  parent: string | null;
  /** Archived itself (decision 118). */
  archived: boolean;
  /** Archived, inside an archived deck, or in an archived collection; such a deck is left off the list. */
  hidden: boolean;
  /** When a card in it was last answered (an answer undone aside); `null` for never. */
  lastStudied: number | null;
  /** When the deck or a card in it last changed. */
  changed: number;
  /** When the deck's next prompt comes due, once none is due now: when a resting deck comes round again. `null` while something is due, or with nothing scheduled. */
  nextDue: number | null;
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
  /** New cards Review due on this deck begins today: its oldest cards with a prompt never reviewed (none begun today), as many as the day's slots left, less any due (they count as due). */
  newCards: number;
  /** Cards begun today with a prompt still new and none due: Review due asks their new prompts without a slot. */
  startedCards: number;
  /** As `newCards`, when every deck is reviewed: the slots go to the library's oldest cards, so this is the deck's share. */
  newTaken: number;
  /**
   * As `newCards`, for Review due on this deck and every deck inside it: the
   * first cards across them all, as many as the day's slots left, less any
   * that are due. Not the sum of their own counts (decision 112).
   */
  treeNewCards: number;
  /** New cards Review due may still begin today, across the library (the same for every deck). */
  newLeft: number;
  /** The language new code blocks in the deck start in, as a short lower-case name; empty for none. */
  codeLanguage: string;
  /** Assessment dates, `YYYY-MM-DD`, in order. */
  assessments: string[];
  /** Every card in the deck is nice to learn, not must-learn. */
  nice: boolean;
}

/** Where a card stands. Due wins: a mastered card that is due is due. */
export type CardState = "new" | "learning" | "mastered" | "due";

export type CardKind = "basic" | "reversed" | "cloze" | "typed" | "multiple_choice" | "picture";

/** What a list of cards can be sorted by, each from its least: the oldest, the soonest, the longest ago, the least known, A to Z. */
export type CardSortKey = "added" | "due" | "studied" | "known" | "question";

/** How a list is sorted. A card with nothing to sort by (never studied, or with no question) goes last either way. */
export interface CardSort {
  key: CardSortKey;
  reversed: boolean;
}

/**
 * What a list shows: cards holding every word of `text` (case and accents ignored), in `deck` or a deck inside it
 * (only `deck` itself when `own`), that every filter lets through. A filter left out or `null` lets every card
 * through; an empty choice lets none.
 */
export interface BrowseQuery {
  text: string;
  deck: string | null;
  own?: boolean;
  /** Only drafts and cards with a suggested change; left out, drafts are left out. */
  drafts?: boolean;
  states?: readonly CardState[] | null;
  /** Only cards in one of these decks themselves, not in decks inside them. */
  decks?: readonly string[] | null;
  kinds?: readonly CardKind[] | null;
  /** Only cards with one of these tags, or one under it (`a::b` is under `a`), case ignored. */
  tags?: readonly string[] | null;
  /** Only cards with a prompt learnt and then got wrong 4 times or more. */
  forgotten?: boolean;
  /** Only suspended cards, or none of them. */
  suspended?: boolean | null;
  /** Left out: deck by deck, each deck's oldest card first. */
  sort?: CardSort | null;
}

/** Who wrote a draft or a suggested change, and what from. */
export interface DraftNote {
  /** The tool's name, at most 120 characters. */
  by: string;
  /** A document's title or path, at most 300 characters. */
  source: string | null;
  /** The passage the card came from, at most 4,000 characters. */
  passage: string | null;
}

/** An assistant's change to a card: the fields it names replace the card's own when kept. */
export interface Suggestion {
  front: string | null;
  back: string | null;
  extra: string | null;
  tags: string[] | null;
  note: DraftNote;
}

/** What keeping or discarding did; `gone` counts cards deleted meanwhile. */
export interface KeepCounts {
  drafts: number;
  suggestions: number;
  gone: number;
  /** Left waiting: what waits changed since it showed. Absent for none. */
  changed?: number;
}

/** How many drafts and suggested changes wait. */
export interface DraftCounts {
  drafts: number;
  suggestions: number;
}

/** A suggested change: the fields it sets, as safe HTML (`null` for one it leaves), and who wrote it. */
export interface SuggestionView {
  frontHtml: string | null;
  backHtml: string | null;
  extraHtml: string | null;
  tags: string[] | null;
  note: DraftNote;
}

/** A card waiting in Drafts: a draft (`draft` set), or a card with a suggested change. */
export interface DraftCard {
  id: string;
  deck: string;
  kind: CardKind;
  frontHtml: string;
  backHtml: string;
  extraHtml: string;
  /** A multiple-choice card's other choices, as Keep keeps them. */
  choicesHtml: string[];
  tags: string[];
  /** Which content this is: Keep and Discard given it leave the card waiting if it has changed since. */
  version: string;
  draft: DraftNote | null;
  suggestion: SuggestionView | null;
}

/** The most cards one `draftCards` shows. */
export const MOST_DRAFTS_SHOWN = 100;

/** Whether the local server is answering: off, listening, its port taken by another app, or failed to start. */
export type ConnectionsState = "off" | "listening" | "portInUse" | "failed";

/** Settings › Connections: the local server other apps reach Kata through, on this computer only. */
export interface Connections {
  on: boolean;
  port: number;
  /** What other apps send to be let in. */
  key: string;
  /** Web addresses let in without the key. */
  allowed: string[];
  state: ConnectionsState;
  /** Where the `kata` command installs to, in full; `null` with no home folder. */
  command: string | null;
  installed: boolean;
}

/** What installing the `kata` command did. */
export type Installed = { kind: "installed"; path: string } | { kind: "refused"; message: string };

export interface BrowseRow {
  id: string;
  deck: string;
  kind: CardKind;
  /** The first non-empty line of the front as typed, a cloze card's answers blanked (`[…]`), at most 200 characters. Show as text, never as HTML. */
  front: string;
  state: CardState;
  /** Who wrote it, while it is a draft. */
  draft: DraftNote | null;
  /** When it is next asked (ms); `null` when never studied or suspended. */
  due: number | null;
  /** When it was last answered (ms). */
  studied: number | null;
  /** When it was added (ms). */
  added: number;
  /** Whole days it is likely to be remembered, by its weakest prompt; `null` when never studied. */
  known: number | null;
  suspended: boolean;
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
  /** Never asked until it is brought back. */
  suspended: boolean;
  tags: string[];
  /** A picture card's boxes that can't be read, as written: they ask nothing. */
  brokenBoxes: string[];
}

/** How a session asks: Flip schedules; the practice modes ask by typing, picking or pairing; Cram asks everything. */
export type StudyMode = "flip" | "typed" | "multiple_choice" | "match" | "cram";

/** How well an answer went. */
export type Grade = "again" | "hard" | "good" | "easy";

/** Where to study: every deck, or one. */
export type Scope = { kind: "all" } | { kind: "deck"; deck: string };

/**
 * The user's day, as the core takes it: the device's time zone, by its IANA
 * name (such as `Australia/Sydney`), and an instant in the day (ms), now or
 * when a session began, within 36 hours of now. The core works out the
 * day's date, its start and its end from the time zone database.
 */
export interface Day {
  zone: string;
  now: number;
}

/**
 * A day as the core worked it out and counted it: the one source of the
 * app's dates and midnights, so the app never works a day out for itself.
 */
export interface CountedDay {
  /** Its date, as days since 1970-01-01. */
  localDay: number;
  /** Its first moment (ms). */
  startMs: number;
  /** The next day's first moment (ms): the first not in this day. */
  endMs: number;
}

/** When the next review falls due, and the date the core counts it on in the user's zone. */
export interface NextDue {
  /** The instant (ms). */
  at: number;
  /** Its date, as days since 1970-01-01. */
  localDay: number;
}

/** Every deck with its counts, and the day they were counted for. */
export interface DeckList {
  day: CountedDay;
  decks: DeckSummary[];
}

/** What a study session asks. */
export interface StudyQuery {
  scope: Scope;
  mode: StudyMode;
  /** The user's day: new cards begun on it take its slots, and with a daily time Flip asks its cards. */
  day: Day;
  /** The most cards the session asks, or `null` for every one the mode asks. */
  cards: number | null;
  /** What Flip asks; today's offer when left out. */
  ask?: Ask;
  /** Every prompt the session has been given, whether waiting, skipped, set aside or answered (an answer may not have reached the core yet): every page leaves them out, and counts without them; a later page of today's offer is refused with fewer than it gave. */
  holding?: PromptRef[];
}

/**
 * What a Flip session asks: today's offer (with a daily time or on a
 * holiday, else everything due and the day's new cards); everything due
 * and the day's new cards whatever the daily time (a deck's "due in all",
 * and "Keep going"); or, before a holiday, what falls due while away.
 */
export type Ask = "today" | "allDue" | "early";

/** The daily times a person can choose, in minutes. */
export const DAILY_MINUTES: readonly number[] = [5, 10, 15, 20, 30, 45, 60];

/** A setting that syncs, by its stored name. */
export type SettingName = "daily_minutes" | "easy_days" | "holidays" | "new_per_day" | "early_days" | "current_share" | "current_days" | "near_days" | "final_days" | "final_cards" | "assistant_cards" | "tool_cards";

/** What an assessment's last days offer besides what's due, weakest first (decision 96). */
export type FinalCards = "likely_forget" | "every_card";

/** Days off, `from` to `to` inclusive, as `YYYY-MM-DD`. */
export interface Holiday {
  from: string;
  to: string;
}

/** The workload settings, each its value or its default. */
export interface Workload {
  /** Minutes a day, one of 5, 10, 15, 20, 30, 45 or 60, or `null` for no limit. */
  dailyMinutes: number | null;
  /** Easy weekdays, 1 Monday to 7 Sunday, sorted. */
  easyDays: number[];
  holidays: Holiday[];
  newPerDay: number;
  earlyDays: number;
  currentShare: number;
  currentDays: number;
  nearDays: number;
  /** The last days before an assessment, kept for review: its deck's new cards are spread over the days before them. */
  finalDays: number;
  finalCards: FinalCards;
  /** How cards from assistants (through MCP) arrive (decision 67). */
  assistantCards: Arrival;
  /** How cards from other apps (through the AnkiConnect door) arrive. */
  toolCards: Arrival;
}

/** Drafts wait to be kept; straight cards are studied at once, and an edit is made at once. */
export type Arrival = "drafts" | "straight";

/** What today offers, and what Home says about it. */
export interface Today {
  /** The day this is for. */
  day: CountedDay;
  /** The day's time (ms), or `null` with no daily time set. */
  budgetMs: number | null;
  /** Time today's answers took, every device's, undone ones left out, each 2 s at least, and a distracted one (over a minute and five times its deck's usual) counted as a usual answer in its deck. */
  usedMs: number;
  /** The prompts to ask, in order. */
  offered: PromptRef[];
  /** How many of the offered each deck has: deck id and count, by deck id. */
  byDeck: [string, number][];
  /** The offered cards asked only for new prompts: the rest are due. A card with a prompt due counts as due. */
  offeredNewCards: number;
  /** Whole minutes left, rounded up; `null` with no daily time. */
  minutesLeft: number | null;
  /** Whether due prompts are left out: then `catchingUp` says the days their work takes, and Home keeps a line for it. */
  dueLeftOut: boolean;
  /** Nice-to-learn cards with a prompt, due or new, that today leaves out. */
  niceWaiting: number;
  /** On a holiday, its last local day (days since 1970); holidays that overlap or follow on count as one. */
  holidayUntil: number | null;
  /** In the days before a holiday, the prompts that fall due during it, soonest first, to study early. */
  early: PromptRef[];
  /** With a daily time, each assessed deck whose new cards are being spread before its last days (decision 96). */
  plans: DeckPlan[];
}

/** An assessed deck's new cards, spread over the days before its last days. */
export interface DeckPlan {
  deck: string;
  /** New prompts to learn from today, those begun today included. */
  newPrompts: number;
  /** The last day of the spread, `YYYY-MM-DD`. */
  until: string;
  /** About how many minutes a day they take, rounded up. */
  minutesADay: number;
}

/** One prompt: a card and what of it is asked (`front`, `back`, or a cloze, `c1`...). */
export interface PromptRef {
  card: string;
  key: string;
}

/** What the review screen needs to ask one prompt; the `Html` fields are safe HTML. */
export interface PromptView {
  prompt: PromptRef;
  deck: string;
  kind: CardKind;
  front: string;
  back: string;
  extra: string;
  choices: string[];
  frontHtml: string;
  backHtml: string;
  extraHtml: string;
  choicesHtml: string[];
}

export interface StudyPrompt {
  view: PromptView;
  state: CardState;
  /** The answer as plain text, when it is short enough to type or pick. Show as text, never as HTML. */
  answer: string | null;
  /** Multiple choice only: the right answer and three wrong ones, in an order fixed by the prompt. */
  options: string[];
}

export interface StudyPage {
  prompts: StudyPrompt[];
  /** Pass back for the next page; `null` on the last. */
  next: string | null;
  /**
   * How many prompts this page and the ones after it ask, as things stand
   * when it's read. Every page of Flip and Cram, and of a session with a card
   * limit, is counted; other practice sessions count the first page only (`null` after).
   */
  total: number | null;
}

/** An answer queued; it is written behind the page. */
export interface Queued {
  /** Pass to `retract` to undo it. */
  ticket: string;
}

/** How the write queue stands. */
export interface WriteState {
  /** Answers or undos still to be written. */
  saving: boolean;
  /** Why the write at the head of the queue failed; it waits for `retryWrites`. */
  failed: string | null;
  /** Answers dropped since last asked (their card was deleted, or no longer asks that prompt), each told once. */
  gone: string[];
}

/**
 * What became of an editor's last queued edit of a card; `edit` is the
 * number `editCardLater` gave it, so a result always names its own edit.
 * Written (`outcome`), or refused when written (`refused`: a deck deleted
 * since it was shown).
 */
export type SettledEdit = { edit: number; outcome: EditOutcome } | { edit: number; refused: CoreErrorDetail };

/** The longest editor label the core takes; letters, digits, `-` and `_` only. */
export const MAX_EDITOR_LABEL = 64;

/** What quitting now would leave unsaved, by kind. */
export interface Unsaved {
  answers: number;
  edits: number;
  /** Undoing answers. */
  undos: number;
}

/** What opening found, to tell once: of the writes kept from quitting anyway last time, or a command it waited for. */
export type OpeningNotice =
  /** Some kept writes couldn't be written yet: they are written before anything else, and what that finds is told then. */
  | { kind: "stillSaving" }
  /** Kept writes wait in the data folder, but this Kata can't hold it alone: they are written when a Kata next does. */
  | { kind: "keptWaiting" }
  /** Every write kept in `file`, named in Kata's data folder, is saved, but the file couldn't be removed. */
  | { kind: "notRemoved"; file: string }
  /** A file of kept writes couldn't be read: set aside, whole, as `file`, named in Kata's data folder. */
  | { kind: "setAside"; file: string }
  /** A file of kept writes, named in Kata's data folder, couldn't be taken in: left as it was, its writes saved at a later open. */
  | { kind: "leftAsItWas"; file: string }
  /**
   * A kept edit wasn't written, for `why`. `front` names the card as it
   * reads now, or last read if it was deleted; `keptIn` is the file in
   * Kata's data folder the edit is kept in, or `null` if it couldn't be kept.
   */
  | { kind: "editNotApplied"; front: string; why: NotAppliedWhy; keptIn: string | null }
  /** Kata waited, before opening, for a `kata` command or an assistant working on the library directly (begun with Kata closed): until it `finished`, or as long as it waits, opening beside it then. */
  | { kind: "waitedForCommand"; finished: boolean };

/**
 * Why a kept edit wasn't written: the card had changed elsewhere and that
 * change stands; the card was deleted elsewhere; or the edit moved it to a
 * deck deleted elsewhere, so the card is left as it was.
 */
export type NotAppliedWhy = "changedElsewhere" | "cardDeleted" | "deckDeleted";

/** How long a queued edit waits after its last change before it is written. */
export const EDIT_DELAY_MS = 500;

/** Whether accents count when a typed answer is checked. */
export type Accents = "count" | "ignore";

export interface TypedVerdict {
  right: boolean;
  /** The answer the prompt asks for. Show as text, never as HTML. */
  expected: string;
}

/** The longest typed answer the core checks, in characters. */
export const MAX_TYPED = 1_000;

/** The most rows a page may hold. */
export const MAX_PAGE = 500;

/** Longest name for a deck or collection, in characters. */
export const MAX_NAME = 120;

/** The most characters of search text the core takes. */
export const MAX_SEARCH = 200;

/** The most a card field holds, in UTF-8 bytes; a card's options count together. */
export const MAX_FIELD_BYTES = 256 * 1024;

/** The largest image kept, in bytes. */
export const MAX_MEDIA_BYTES = 20 * 1024 * 1024;

/** The longest deck code language name, in characters. */
export const MAX_LANGUAGE = 32;

/** The longest tag, in characters. */
export const MAX_TAG = 120;

/** A field the editor writes, named when it is too large. */
export type FieldName = "front" | "back" | "extra" | "choices" | "tags" | "image";

/** A card to add. */
export interface CardInput {
  kind: CardKind;
  front: string;
  back: string;
  extra: string;
  /** A multiple-choice card's own wrong options. */
  choices: string[];
  /** None when left out. Typed ones are one word each (`MAX_TAG`); an imported card's may be more. */
  tags?: string[];
}

/** A card as the editor shows it. `seen` goes back with the next edit. */
export interface EditableCard {
  id: string;
  deck: string;
  kind: CardKind;
  front: string;
  back: string;
  extra: string;
  choices: string[];
  /** Nice to learn by its own mark (not its deck's). */
  nice: boolean;
  tags: string[];
  /** The keys of every question of it ever studied, those it no longer asks too: their progress comes back with them. */
  studied: string[];
  seen: string;
}

/** What an edit changes; a field left out is left as it is. */
export interface CardEdit {
  deck?: string;
  kind?: CardKind;
  front?: string;
  back?: string;
  extra?: string;
  choices?: string[];
  /** Nice to learn by its own mark. */
  nice?: boolean;
  /** Every tag it has after. */
  tags?: string[];
}

/** What the computer's rustfmt gave. */
export type RustfmtOutcome =
  | { kind: "formatted"; code: string }
  | { kind: "unreadable"; line: number | null; message: string }
  | { kind: "missing" }
  | { kind: "timedOut" }
  | { kind: "failed"; message: string };

/** A card being written, as it will be studied: each field as the core renders it. */
export interface CardPreview {
  frontHtml: string;
  backHtml: string;
  extraHtml: string;
  choicesHtml: string[];
}

/** What saving an edit did. Nothing is written unless it is `saved`. */
export type EditOutcome =
  | { kind: "saved"; seen: string }
  /** A field it sets changed since it was read (here or on another device), or the kind, for its text: the card now. */
  | { kind: "changedElsewhere"; card: EditableCard }
  /** Deleted since it was read. */
  | { kind: "gone" };

/** Why a name was refused. */
export type NameProblem = "empty" | "long" | "control";

/** A deck, collection or card, as deletes and archives name them. */
export interface EntityRef {
  kind: "deck" | "collection" | "card";
  id: string;
}

/** What deleting a deck takes: it and every deck inside it, and their cards. */
export interface DeleteCounts {
  decks: number;
  cards: number;
}

/** How many days Recently deleted keeps a delete (decision 122). */
export const KEPT_DAYS = 30;

/** One delete in Recently deleted. */
export interface Deleted {
  /** The delete's time (ms). */
  at: number;
  what: EntityRef;
  /** Its name, or a card's front's first line. */
  name: string;
  /** For a card, the name of the deck it was in, once known; `null` for cards deleted together from several, and for anything else. */
  deck: string | null;
  /** The decks it took, itself included for a deck. */
  decks: number;
  cards: number;
}

/** One deck or collection archived itself. */
export interface Archived {
  what: EntityRef;
  name: string;
  /** The decks it holds, itself included for a deck. */
  decks: number;
  cards: number;
}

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
  /** A time zone name the core's time zone database doesn't hold, as sent. */
  | { kind: "unknownZone"; zone: string }
  /** The card, review, deck or collection is gone since it was shown (study and naming commands). */
  | { kind: "gone" }
  /** A field past `MAX_FIELD_BYTES`, or an image past `MAX_MEDIA_BYTES`. */
  | { kind: "tooLarge"; field: FieldName }
  /** Bytes that aren't a PNG, JPEG, GIF, WebP or SVG image. */
  | { kind: "notAnImage" }
  | { kind: "failed"; message: string }
  /** A file to import that can't be read: what's wrong and what to do, in words to show as they are. */
  | { kind: "unreadable"; message: string }
  /**
   * A read that offers cards, refused while `answers` given can't be saved
   * yet (a write failed): it would offer them again. Saving them first
   * answers it. `elsewhere` when those kept from last time wait because
   * another copy of Kata holds the library; `unlocked`, how many of them
   * wait because Kata couldn't lock its data folder.
   */
  | { kind: "answersWaiting"; answers: number; elsewhere: boolean; unlocked: number }
  /** Refused for now while something else finishes (another library opening, an import, a `kata` command at work): words to show as they are, saying when to try again. */
  | { kind: "notYet"; message: string };

export class CoreError extends Error {
  readonly detail: CoreErrorDetail;

  constructor(detail: CoreErrorDetail) {
    super(detail.kind);
    this.name = "CoreError";
    this.detail = detail;
  }
}

/** Answers that wait to be saved, and whether another copy of Kata holds the library meanwhile, or Kata couldn't lock its data folder. */
export interface Waiting {
  answers: number;
  elsewhere: boolean;
  /** How many of `answers` wait because Kata couldn't lock its data folder. */
  unlocked: number;
}

/** The answers that wait to be saved, when `error` refuses a read that offers cards until they are; otherwise `null`. */
export function answersWaiting(error: unknown): Waiting | null {
  return error instanceof CoreError && error.detail.kind === "answersWaiting" ? { answers: error.detail.answers, elsewhere: error.detail.elsewhere, unlocked: error.detail.unlocked } : null;
}

/** The time zone `error` says the core doesn't know, or `null` for any other error. */
export function unknownZone(error: unknown): string | null {
  return error instanceof CoreError && error.detail.kind === "unknownZone" ? error.detail.zone : null;
}

/** Whether `error` says the thing named was deleted, perhaps on another device. */
export function isGone(error: unknown): boolean {
  return error instanceof CoreError && error.detail.kind === "gone";
}

/** An import under way, as the core knows it. */
export type ImportId = number;

/** The most cards one page of an import's table holds. */
export const MAX_IMPORT_CARDS = 200;

/** How a file's cards already here come in again (decision 85). */
export type AgainChoice = "update" | "replace" | "readAgain" | "addNewOnly";

/** What a text file's column holds. */
export type ColumnRole = "front" | "back" | "extra" | "tags" | "skip";

/** Where a field goes. `picture` is a picture card's picture and boxes, which stay where they are. */
export type FieldSide = "front" | "back" | "extra" | "picture" | "tags" | "out";

/** How a card's fields are read: as the Markdown typed in them, or as they show. */
export type TextAs = "markdown" | "plain";

/** What a row of the import's table says of a tag: every card inside gets it, it stays as the file and the rows above have it, or no card inside has it. */
export type TagChoice = "add" | "keep" | "out";

/** Where to import into: a collection already here, a new one by its name, or none. */
export type IntoChoice = { id: string } | { name: string } | "nowhere";

/** What was chosen on a row of the import's table. What it leaves out follows the row above, then the file. */
export interface RowChoice {
  include?: boolean;
  /** For a deck's row only: a card goes where its deck does. */
  collection?: IntoChoice;
  kind?: CardKind;
  text?: TextAs;
  tags?: Record<string, TagChoice>;
}

/** What a source type's cards come in as, or that they stay out. What it leaves out is as the file has it. */
export interface TypeChoice {
  kind?: CardKind;
  out?: boolean;
}

/** What stands in for a side a card lacks: one of its fields by its place, or words of your own. */
export type WithChoice = { field: number } | { words: string };

/** What stands in for each side a card lacks. */
export interface SidesGiven {
  front?: WithChoice;
  back?: WithChoice;
}

/** How a card that lacks something is settled: kept, with what stands in for each side it lacks; left out; or asked about again, whatever its type settles. */
export type SettleChoice = { keep: SidesGiven } | "out" | "asked";

/** How the cards of a type that lack the same are settled together. */
export interface GroupChoice {
  /** The type's id; empty for text. */
  type: string;
  why: SkipWhy;
  settle: SettleChoice;
  /** Decks ticked since, by their paths: it isn't said of their cards, nor of those of the decks inside them. */
  except?: string[][];
}

/** What a field of a note holds: words or a picture, or a cloze that hides something. */
export type FieldHeld = "nothing" | "words" | "cloze";

/** How one card is settled by itself, and what it lacked then: that holds though something chosen since completes it. */
export interface AloneChoice {
  why: SkipWhy;
  settle: SettleChoice;
  /** What each of its fields held then: mended in its file since, it is held to nothing it no longer lacks. */
  held?: FieldHeld[];
}

/** The choices a plan is built with: only what was chosen. */
export interface PlanOptions {
  again?: AgainChoice;
  /** Cards deleted here come back, as new cards. */
  restore?: boolean;
  /** For text, what each column holds. */
  roles?: ColumnRole[];
  /** By the deck's path in the file, top first; the empty path is everything. */
  decks?: { path: string[]; row: RowChoice }[];
  /** By the card's key. */
  cards?: Record<string, RowChoice>;
  /** Where each source type's fields go, by the type's id. */
  fields?: Record<string, FieldSide[]>;
  /** What each source type's cards come in as, by the type's id. */
  types?: Record<string, TypeChoice>;
  /** How each card that lacks something is settled, by its key. */
  settled?: Record<string, AloneChoice>;
  groups?: GroupChoice[];
}

/** Why something is left out of an import. */
export type SkipWhy = "imageOcclusion" | "tooLarge" | "noCards" | "badId" | "emptyFront" | "emptyBack" | "noCloze" | "repeat" | "alreadyHere" | "deletedHere" | "pictures";

/** A file a card uses that doesn't come in, and why. */
export interface NotKept {
  name: string;
  why: "sound" | "notAnImage" | "tooLarge" | "missing";
}

/** Where an import writes to: a collection, one it makes having no id yet, or no collection, with neither. */
export interface IntoCollection {
  name: string | null;
  id: string | null;
}

/** A collection an import's new cards were sent to, or none, with neither name nor id. */
export interface WentInto {
  name: string | null;
  id: string | null;
  /** Its place in the plan's list, where it may have had no id yet or another name. */
  at: number;
}

/** A value on a row of the import's table. */
export interface TableCell<T> {
  /** `null` when the cards inside hold more than one. */
  value: T | null;
  /** Chosen on this row. */
  set: boolean;
  /** Rows inside it that chose something else. */
  differ: number;
}

/** Whether a row's cards come in, or have a tag: all, none or some of them. */
export type Tick = "on" | "off" | "some";

/** One of a row's tags. */
export interface RowTag {
  name: string;
  /** The cards inside that have it, or would but for being left out. */
  cards: number;
  tick: Tick;
  /** Added for this import, on this row or on one above it. */
  added: "here" | "above" | null;
}

/** Whether a card that lacks something waits to be settled, or was kept or left out. */
export type Stands = "asks" | "kept" | "left";

/** What a card lacks, or did until it was settled. */
export interface CardCheck {
  why: SkipWhy;
  stands: Stands;
  /** Settled with its type's others. */
  together: boolean;
}

/** The cards of one type that lack the same. */
export interface CheckGroup {
  /** The type's id; empty for text. */
  type: string;
  why: SkipWhy;
  cards: number;
  /** Those still to settle. */
  asks: number;
  /** Those of them something was said of by themselves, or that were given their other side: leaving the others out leaves them. */
  alone: { key: string; path: string[]; /** What each of its fields holds. */ held: FieldHeld[]; /** What it was given for its other side. */ given: SidesGiven | null }[];
  /** Those that were settled and come in. */
  kept: number;
  /** Those settled together, not each by itself. */
  together: number;
}

/** The cards of one source type in a deck. */
export interface RowType {
  id: string;
  cards: number;
  /** Those in no deck inside it. */
  own: number;
}

/** The cards still to settle in a deck and the decks inside it. */
export interface RowAsks {
  cards: number;
  /** The first of them: the deck's own come before those inside it. */
  first: { key: string; path: string[]; /** The type's id; empty for text. */ type: string; why: SkipWhy };
}

/** A deck's row; the first, with an empty path, is everything's. */
export interface DeckRow {
  path: string[];
  /** Cards in it and the decks inside it. */
  total: number;
  /** Those this import writes. */
  cards: number;
  /** Those in no deck inside it. */
  own: number;
  /** Those not here yet, which go to its collection; the others stay where they are. */
  fresh: number;
  /** Those here already that this import doesn't write. */
  stays: number;
  /** Those that take the type, text and tags chosen; the others stay as they are here. */
  takes: number;
  tick: Tick;
  /** The place of a collection in the plan's list: where its new cards go, or, when none are new, where its cards are. */
  collection: TableCell<number>;
  kind: TableCell<CardKind>;
  /** `null` for a source with only one way to read its text. */
  text: TableCell<TextAs> | null;
  /** The source types of its cards. */
  types: RowType[];
  /** The groups of cards lacking the same that were left out together and have cards inside. */
  left: { type: string; why: SkipWhy }[];
  /** Its cards still to settle; `null` when there are none. */
  asks: RowAsks | null;
  /** The first few of its tags that come in, those added first, then the most used. */
  tags: RowTag[];
  /** How many of its tags come in. */
  tagCount: number;
}

/** One card's row. */
export interface CardRow {
  /** What its choices are sent by. */
  key: string;
  /** The first line of its front, its clozes blanked. */
  front: string;
  kind: CardKind;
  text: TextAs | null;
  included: boolean;
  /** Whether it takes what is chosen; one that doesn't stays as it is here. */
  takes: boolean;
  /** How it stands to the library; `skipped` can't come in as things are chosen. */
  state: "new" | "changed" | "same" | "deleted" | "skipped";
  why: SkipWhy | null;
  /** Its source type's id; empty for text. */
  type: string;
  check: CardCheck | null;
  tags: RowTag[];
  tagCount: number;
}

/** A source card as it will come in, for `previewCard`. */
export interface CardAs {
  kind: CardKind;
  front: string;
  back: string;
  extra: string;
  /** A multiple-choice card's other choices, for one here already. */
  choices: string[];
  tags: string[];
  /** The images it links that can't be shown until it is imported. */
  images: number;
  /** What it still lacks to come in. */
  lacks: SkipWhy | null;
}

/** Which notes a page is asked for: a type's in one deck, or those of a type that lack the same. */
export interface NotesOf {
  /** The type's id; empty for text. */
  type: string;
  within: { deck: string[] } | { lacking: SkipWhy };
  /** Starts the page at the card with a key, or at the first still to settle from the page's place on; an empty page where there is none. */
  seek?: { card: string } | "asks";
}

/** One field of a note, as it reads. */
export interface FieldText {
  text: string;
  /** The picture it shows, by its `media/` address, or by the file's name for it when it can't be shown yet. */
  picture: string | null;
  /** What it would give a card. */
  held: FieldHeld;
}

/** One note, with its fields. */
export interface ImportNote {
  /** Its card's key. */
  key: string;
  /** The deck it is in. */
  path: string[];
  /** The first line of its front, or of what it has. */
  front: string;
  fields: FieldText[];
  /** Where each field goes, as its type says. */
  sides: FieldSide[];
  check: CardCheck | null;
  /** What it was given for one side, while it waits for the other. */
  given: SidesGiven | null;
  tags: RowTag[];
}

export interface ImportNotes {
  notes: ImportNote[];
  /** The place of the first of them. */
  from: number;
  /** For the first page of notes that lack something: how many still to settle have something in each field. */
  holding: number[];
}

/** A type of card the source has, and what it becomes. */
export interface SourceType {
  /** What its fields' choices are sent by. */
  id: string;
  name: string;
  kind: CardKind;
  stock: boolean;
  styled: boolean;
  notes: number;
  /** Each field, where it goes, and where it goes unless chosen. */
  fields: { name: string; side: FieldSide; usual: FieldSide }[];
  /** Its cards were chosen to stay out. */
  out: boolean;
  /** The field that holds the shapes over a picture, which has no words. */
  shapes: number | null;
  /** The side none of its fields fill, which each of its cards lacks. */
  lacks: FieldSide | null;
}

/** What a file holds and what importing it would do. Building one writes nothing. */
export interface ImportPlan {
  /** Which plan this is: Import names it, so only the plan shown is written. */
  version: number;
  /** The file's name, or empty for pasted text. */
  file: string;
  /** Where the cards come from, in words: "Anki", "Mochi", "Quizlet"… */
  source: string;
  /** The collections its decks go to, then any others its cards here are in; the table's rows name them by place. */
  collections: IntoCollection[];
  /** Cards that will be written, new and already here. */
  cards: number;
  /** The table: everything, then each deck after the one it is in. */
  rows: DeckRow[];
  /** The deck each card with a choice of its own is in, by the card's key. */
  cardsAt: { key: string; path: string[] }[];
  types: SourceType[];
  /** The cards that lack something, by their type and what that is, the smallest group first. */
  checks: CheckGroup[];
  /** What the file holds, whatever is chosen. */
  inFile: { reviews: number; images: number };
  /** Cards that had a video, web page or script, which don't come in; and fields too tangled to convert, kept as plain text. */
  content: { removed: number; readAsText: number };
  progress: { new: number; review: number; learning: number; suspended: number; partlySuspended: number; answers: number };
  media: { images: number; sounds: number; keptBytes: number; notKept: NotKept[] };
  /** Only when the file matches cards already here: what each way in would change. `toAddTo` counts the pictures' cards that gain questions where only new cards come in. */
  again: { same: number; changed: number; toRead: number; toUpdate: number; toReplace: number; toAddTo: number; added: number; newAnswers: number; editedInKata: number; deletedInKata: number } | null;
  /** The way in this plan was built for. */
  chosen: AgainChoice;
  /** The archived collection and decks the import adds to or updates, top first; importing restores them. */
  comesBack: string[];
  skipped: { why: SkipWhy; count: number }[];
  /** For text: its columns, what each holds, and a few rows. */
  columns: { names: string[]; roles: ColumnRole[]; sample: string[][] } | null;
}

/** What an import wrote. */
export interface ImportSummary {
  added: number;
  updated: number;
  answers: number;
  /** The collections new cards were sent to. */
  collections: WentInto[];
  /** The collections the decks that took them are in as it ends: a deck moved meanwhile takes its cards along. */
  nowIn: IntoCollection[];
  movedFromFuture: number;
  notKept: NotKept[];
  skipped: { why: SkipWhy; count: number }[];
  /** Cards written when Stop was pressed; `null` when it finished. */
  stoppedAt: number | null;
  /** The cards the plan held. */
  total: number;
}

/** How an import is going. */
export type ImportRun =
  | { state: "waiting" }
  | { state: "running"; done: number; total: number; stage: "media" | "cards" }
  | { state: "done"; summary: ImportSummary }
  | { state: "failed"; message: string };

/** Where sync stands. */
export type SyncState =
  | { kind: "off" }
  | { kind: "starting" }
  | { kind: "waitingForIcloud" }
  | { kind: "syncing"; applied: number; claimed: number }
  | { kind: "synced" }
  | { kind: "waiting" }
  | { kind: "newerKata" }
  | { kind: "damaged"; file: string }
  | { kind: "notDownloaded"; file: string }
  | { kind: "folderGone" }
  | { kind: "diskFull" }
  | { kind: "failed" };

/** Decision 97: another device's newest change dated over a day ahead of this device's clock. */
export interface ClockAhead {
  /** The name that device gives itself, or "another device". */
  device: string;
  aheadMs: number;
}

/** How sync is going: never a path, only the folder's name. */
export interface SyncStatus {
  folder: string | null;
  state: SyncState;
  /** The state in words, as of when it was asked for. */
  line: string;
  lastOkMs: number | null;
  /** When a round last brought changes in, since sync started. */
  broughtMs: number | null;
  waiting: number;
  asking: number;
  /** The last round couldn't read all of the folder: it may hold more than has come in. */
  unread: boolean;
  /** A backup's date that says some device's clock looks wrong. */
  clockDoubt: string | null;
  offlineNote: boolean;
  clockAhead: ClockAhead | null;
}

/** A point to rewind to (decision 71): the end of an hour with changes. */
export interface RewindPoint {
  /** Handed back to preview or rewind to it. */
  key: string;
  /** The hour's start. */
  hourMs: number;
}

/** What rewinding to a point would undo. */
export interface RewindPreview {
  /** Answers given since, which the rewind undoes. */
  answers: number;
  /** Answers given before the point and undone since, which it gives back. */
  restoredAnswers: number;
  /** Changes to collections, decks and cards there at the point. */
  edits: number;
  /** Collections, decks and cards made since. */
  added: number;
  deleted: number;
  settings: number;
  /** Images cards used at the point that are no longer here. */
  missingImages: number;
}

/** What a rewind wrote. */
export interface RewindReport {
  /** Collections, decks, cards and settings set back. */
  set: number;
  deleted: number;
  /** Answers given after the point, undone. */
  undone: number;
  /** Answers from before the point undone since, given again. */
  restoredAnswers: number;
}

/** A rewind done, on any device, newest first. */
export interface RewindDone {
  /** The point it rewound to. */
  point: string;
  /** The point that undoes it. */
  undo: string;
  atMs: number;
}

/** How far the rewind under way has got. */
export interface RewindProgress {
  done: number;
  total: number;
}

/** A daily backup. */
export interface BackupInfo {
  /** Handed back to restore it. */
  id: string;
  /** Its UTC date, `yyyy-mm-dd`. */
  day: string;
  size: number;
  /** Made by a device that didn't hold every change. */
  partial: boolean;
}

/** A backup restored into a library of its own, kept on this device only. */
export interface RestoredLibrary {
  id: string;
  label: string;
  /** Images its cards use that this device doesn't have. */
  missingImages: number;
}

/** A library this device keeps: the main one, or a restored backup. */
export interface LibraryInfo {
  id: string;
  label: string;
  open: boolean;
}

/** Images no card uses, on this device. */
export interface UnusedImages {
  count: number;
  bytes: number;
}

/** One of the next 7 days' load. */
export interface NextDay {
  /** Days since 1970, in the zone asked in. */
  localDay: number;
  /** Prompts due that day; today's with every one overdue. */
  prompts: number;
  /** The minutes they are expected to take, at your recent pace. */
  minutes: number;
  /** The daily time, if one is set. */
  dailyMinutes: number | null;
}

/** What the Stats screen shows (decision 69): progress, never streaks or rankings. */
export interface Stats {
  /** Cards mastered over time: each day (days since 1970) the count changed on, with the count at its end, oldest first. */
  mastered: readonly (readonly [number, number])[];
  /** Cards answered on each of the last 30 days, today last. */
  studied: readonly number[];
  /** Of each card's first answer on each of those days, the share Good or Easy; null with no answers. */
  rightFirstTime: number | null;
  /** Today and the 6 days after. */
  nextWeek: readonly NextDay[];
}

/** A formatter only some builds have: the computer's rustfmt, and clang-format, downloaded when first used. */
export type OptionalFormatter = "rustfmt" | "clang";

/** What this build of Kata can do; the screens leave out what it can't. */
export interface Capabilities {
  /** A sync folder, its backups and the first launch's question about it. */
  readonly sync: boolean;
  /** Files from the device: images on cards, and importing from a file. */
  readonly files: boolean;
  /** The local server other apps and assistants reach. */
  readonly connections: boolean;
  readonly formatters: readonly OptionalFormatter[];
}

/** The apps. */
export const EVERY_CAPABILITY: Capabilities = { sync: true, files: true, connections: true, formatters: ["rustfmt", "clang"] };

/** The web demo: everything stays in the browser, and nothing is fetched from elsewhere (decision 146). */
export const DEMO_CAPABILITIES: Capabilities = { sync: false, files: false, connections: false, formatters: [] };

export interface CoreApi {
  readonly capabilities: Capabilities;
  /** The web demo only: empty the library, so the sample decks start again. */
  startAgain?(): Promise<void>;
  /** The web demo only: whether what is done is kept in this browser, or only in memory, as where the browser refuses its private storage. */
  keepsProgress?(): Promise<boolean>;
  appInfo(): Promise<AppInfo>;
  /** Every deck with its counts, today's on the user's `day`, and that day as counted. */
  decks(day: Day): Promise<DeckList>;
  /** The decks `decks` leaves out (archived, inside an archived deck, or in an archived collection), for a deck page and Browse to name them. */
  hiddenDecks(day: Day): Promise<DeckSummary[]>;
  collections(): Promise<CollectionSummary[]>;
  /** A page of the cards `query` matches, after `after` (a page's `next`), `limit` rows at most (1 to 500). */
  browse(query: BrowseQuery, after: string | null, limit: number): Promise<BrowsePage>;
  /**
   * The page of the same list starting at row `index` (0 is the top), with the count. Costs about a count:
   * for a jump, or reading a list again after the library changed; scrolling on uses `browse` with `next`.
   */
  browseAt(query: BrowseQuery, index: number, limit: number): Promise<BrowsePage>;
  /** The tags on the cards in `deck` and the decks inside it, or on every card for `null`: each once, A to Z. */
  tagsUsed(deck: string | null): Promise<string[]>;
  /** The card, or `null` when it is missing or deleted. */
  card(id: string): Promise<CardView | null>;
  /** Make a deck; its id. Names are trimmed and checked. */
  createDeck(name: string, collection: string | null): Promise<string>;
  /** Make a collection; its id. */
  createCollection(name: string): Promise<string>;
  renameDeck(id: string, name: string): Promise<void>;
  renameCollection(id: string, name: string): Promise<void>;
  /**
   * Put the decks inside `parent`, or at the top of `collection` (or of none) when `parent` is `null`: all of them, or
   * none. Inside a deck they take that deck's collection; one inside another of them goes with that one. Refused
   * (`badInput`) into one of them or a deck inside one.
   */
  moveDecks(ids: readonly string[], parent: string | null, collection: string | null): Promise<void>;
  /** Put the decks at the top of a new collection; its id. None is made if they can't move. */
  moveDecksToNew(ids: readonly string[], name: string): Promise<string>;
  /** Archive or restore a deck or collection; each keeps its own flag (decision 118). */
  setArchived(kind: "deck" | "collection", id: string, archived: boolean): Promise<void>;
  /** Archive the decks: all of them, or none. */
  archiveDecks(ids: readonly string[]): Promise<void>;
  /** What deleting the decks would take, archived decks inside included; changes nothing. */
  deleteCounts(ids: readonly string[]): Promise<DeleteCounts>;
  /** Delete the decks with every deck inside them and all their cards, all or none; how much it took. Each can be brought back on its own. */
  deleteDecks(ids: readonly string[]): Promise<DeleteCounts>;
  /** What the collection holds, archived decks included. */
  collectionCounts(id: string): Promise<DeleteCounts>;
  /** Delete a collection with everything in it, brought back as one, or, with `keepDecks`, on its own: its decks are then in none. How much went with it. */
  deleteCollection(id: string, keepDecks: boolean): Promise<DeleteCounts>;
  /** The decks and collections archived themselves, by name. */
  archived(): Promise<Archived[]>;
  /** The deletes of the last 30 days, newest first (decision 122). */
  recentlyDeleted(): Promise<Deleted[]>;
  /** Bring back all one delete took. A deck whose collection is gone comes back in none. */
  restoreDeleted(what: EntityRef): Promise<void>;
  /**
   * A page of the prompts a study session asks, after `after` (a page's `next`), `limit` at most (1 to 500).
   * The session is fixed when its first page is read: a card answered since never comes round again.
   */
  study(query: StudyQuery, after: string | null, limit: number): Promise<StudyPage>;
  /** What today offers on the user's day, once queued writes have landed. */
  today(day: Day): Promise<Today>;
  /**
   * The days, today first, the due work waiting today takes at each day's time, or `null` when nothing due is left
   * out, with no daily time, or on a holiday. Read on its own after `today`, which it takes longer than (decision 107).
   */
  catchingUp(day: Day): Promise<number | null>;
  /** The workload settings, once queued writes have landed. */
  workload(): Promise<Workload>;
  /** What the Stats screen shows on `day`, once queued writes have landed. */
  stats(day: Day): Promise<Stats>;
  /** Set a setting that syncs to `value`, JSON text; `badInput` for a value it can't hold or a name no setting has. */
  setSetting(name: string, value: string): Promise<void>;
  /** Set a deck's assessment dates (`YYYY-MM-DD`), its nice-to-learn mark, or both; one left out is left as it is. */
  setDeckCourse(deck: string, change: { assessments?: string[]; nice?: boolean }): Promise<void>;
  /**
   * Queue an answer, timed now; it is written behind the page, in order. One
   * whose card was deleted, or no longer asks the prompt, by then is dropped
   * and named in `settleWrites`' `gone`.
   */
  review(prompt: PromptRef, grade: Grade, mode: StudyMode, durationMs: number): Promise<Queued>;
  /** Queue undoing the answer `ticket` names, on every device; one never written does nothing. */
  retract(ticket: string): Promise<void>;
  /** Once no answer or undo is left to write, a write has failed, or 5 s have passed: how the queue stands. */
  settleWrites(): Promise<WriteState>;
  /** Try the failed write at the head of the queue again. */
  retryWrites(): Promise<void>;
  /** Resolves once quitting is held because a write still fails (a busy or full disk): what is left. */
  quitHeld(): Promise<Unsaved>;
  /** The quit is held: try what is left again. `null` once it is all written, as the app goes. */
  retryQuit(): Promise<Unsaved | null>;
  /** The quit is held: keep what is left, to save the next time Kata opens, and go. Rejects `failed` when it can't be kept; the quit stays held. */
  quitAnyway(): Promise<void>;
  /** Once the library is open: what writing the writes kept from quitting last time found, each told once. */
  openingNotices(): Promise<OpeningNotice[]>;
  /** Once the writes kept from quitting last time that opening couldn't write are written: what writing them found, each told once. */
  keptWritten(): Promise<OpeningNotice[]>;
  /** Check a typed answer (at most `MAX_TYPED` characters) against the prompt's own. */
  checkTyped(prompt: PromptRef, given: string, accents: Accents): Promise<TypedVerdict>;
  /** When something in `scope` is next due, with the date it falls on in `day`'s zone; `null` when nothing is waiting. */
  nextDue(scope: Scope, day: Day): Promise<NextDue | null>;
  /** Tell the core the first screen has painted, for launch timing. Only the first call counts. */
  launched(): Promise<void>;
  /** Add cards to the deck in one change; their ids. */
  addCards(deck: string, cards: CardInput[]): Promise<string[]>;
  /** The card as the editor shows it, or `null` when it is missing or deleted. */
  cardForEdit(id: string): Promise<EditableCard | null>;
  /** Save `edit` if none of the fields it sets changed since the read that gave `seen` (the kind counts for the text); a change to another field stands beside it. */
  editCard(id: string, seen: string, edit: CardEdit): Promise<EditOutcome>;
  /** Suspend the card, so it is never asked, or bring it back. */
  suspendCard(id: string, on: boolean): Promise<void>;
  /**
   * Queue `edit` from the editor labelled `editor`, written `EDIT_DELAY_MS`
   * after the card's last change, as `editCard` would; its number. A newer
   * edit from the same editor and read replaces one still waiting; each
   * editor's edits stay apart. Checked now: `badId`, `badInput`, `tooLarge`.
   */
  editCardLater(id: string, editor: string, seen: string, edit: CardEdit): Promise<number>;
  /** Once the editor's queued edits of the card are written, what came of its last; `null` if it queued none. Rejects `failed` while the queue waits for a retry with one of them still queued. */
  settleEdit(id: string, editor: string): Promise<SettledEdit | null>;
  /** Write the editor's waiting edit of the card now, then as `settleEdit`. */
  flushEdit(id: string, editor: string): Promise<SettledEdit | null>;
  /** Drop the editor's queued edits of the card, for leaving without saving; one being written now still is. */
  discardEdit(id: string, editor: string): Promise<void>;
  /** Keep an image; the path a card names it by, `media/<name>`. */
  addMedia(bytes: Uint8Array): Promise<string>;
  /** Set the language new code blocks in the deck start in; empty for none. */
  setDeckLanguage(deck: string, language: string): Promise<void>;
  /** What `mode` asks of one card now, as a session shows it; none when it is suspended, missing or deleted. */
  studyCard(id: string, mode: StudyMode): Promise<StudyPrompt[]>;
  /** Render a card as it will be studied, storing nothing; `tooLarge` as on saving. */
  previewCard(card: CardInput): Promise<CardPreview>;
  /** Format Rust with the computer's rustfmt (desktop only), stopped after 5 s. */
  rustfmt(code: string, width: 60 | 80 | 100): Promise<RustfmtOutcome>;
  /** The downloaded clang-format, or `null` until it is kept (and if it changed on disk since). */
  clangFormat(): Promise<Uint8Array | null>;
  /** Keep a downloaded clang-format; `badInput` unless it is exactly the pinned file. */
  keepClangFormat(bytes: Uint8Array): Promise<void>;
  /** Send a chosen file to be imported, in chunks, telling `sent` the bytes sent so far; its import. `unreadable` for a kind of file Kata doesn't read, or one too large. */
  importFile(file: File, sent?: (bytes: number) => void): Promise<ImportId>;
  /** A file dropped on the window since last asked, once; `null` when none was. */
  importDropped(): Promise<ImportId | null>;
  /** Pasted text to import. */
  importText(text: string): Promise<ImportId>;
  /** The import's plan for `options`, read from its file the first time; `unreadable` with words to show for a file that can't be read. */
  importPlan(id: ImportId, options: PlanOptions): Promise<ImportPlan>;
  /** The cards in the deck at `path` itself, as last planned: `count` of them (at most `MAX_IMPORT_CARDS`) from the `from`th. */
  importRows(id: ImportId, path: string[], from: number, count: number): Promise<CardRow[]>;
  /** One of those cards as it will come in; `null` when it can't. */
  importCard(id: ImportId, path: string[], key: string): Promise<CardAs | null>;
  /** A page of notes with their fields, as last planned: `count` of them (at most `MAX_IMPORT_CARDS`) from the `from`th. */
  importNotes(id: ImportId, of: NotesOf, from: number, count: number): Promise<ImportNotes>;
  /** Every tag on the deck at `path`, or on the card in it with the key `card`, left out or not. */
  importTags(id: ImportId, path: string[], card: string | null): Promise<RowTag[]>;
  /** Start writing the import's plan `version`; `badInput` if a newer plan has been built since. */
  importStart(id: ImportId, version: number): Promise<void>;
  /** How the import is going. */
  importProgress(id: ImportId): Promise<ImportRun>;
  /** Stop after the batch being written: only whole batches are kept. */
  importStop(id: ImportId): Promise<void>;
  /** Let the import go, and the copy of its file. */
  importForget(id: ImportId): Promise<void>;
  /** A long field's text kept as a file when it came in, by its `media/<name>.txt` link ("Show all"). */
  mediaText(name: string): Promise<string>;
  /** Calls `listener` each time another app changes the library through Connections; returns the function that stops. */
  onChangedElsewhere(listener: () => void): () => void;
  /** Calls `listener` each time another app asks Kata to show something: one `card` (its id), or else Browse searching `query`; returns the function that stops. */
  onBrowseAsked(listener: (query: string, card: string | null) => void): () => void;
  /** Connections as they stand; `null` on a device without them (a phone). */
  connections(): Promise<Connections | null>;
  /** Turn the server on or off, on `port`, letting `allowed` in without the key; `badInput` for a port below 1024 or an address that isn't one. */
  setConnections(on: boolean, port: number, allowed: string[]): Promise<Connections>;
  /** A new key; apps holding the old one are refused from now. */
  newConnectionsKey(): Promise<Connections>;
  /** Puts the `kata` command where a terminal finds it. */
  installCli(): Promise<Installed>;
  draftCounts(): Promise<DraftCounts>;
  /** Every draft and card with a suggested change, in Browse's order. */
  draftIds(): Promise<string[]>;
  /** The cards `ids` names that still wait, at most `MOST_DRAFTS_SHOWN`. */
  draftCards(ids: string[]): Promise<DraftCard[]>;
  /** Keeps drafts (they join their decks) and suggested changes (their fields replace the card's). */
  keepCards(ids: string[], shown: Record<string, string>): Promise<KeepCounts>;
  /** Discards drafts (to Recently deleted, together) and suggested changes (the card stays as it is). */
  discardCards(ids: string[], shown: Record<string, string>): Promise<KeepCounts>;
  /** How sync is going. */
  syncStatus(): Promise<SyncStatus>;
  /** Choose a folder to sync through, in the system's own picker; the status after. */
  syncChoose(): Promise<SyncStatus>;
  /** Sync through iCloud Drive; null when iCloud Drive is off on this device. */
  syncIcloud(): Promise<SyncStatus | null>;
  /** Decision 70: ask where the cards live (nothing chosen, and nothing in the library yet). */
  firstLaunch(): Promise<boolean>;
  /** Keep this library on this device only. */
  syncDeviceOnly(): Promise<SyncStatus>;
  /** A round now. */
  syncNow(): Promise<void>;
  /** Use the folder as it is, though it looks new. */
  syncUseFolder(): Promise<void>;
  /** The points to rewind to, newest first. */
  rewindPoints(): Promise<RewindPoint[]>;
  /** What rewinding to `point` would undo. */
  rewindPreview(point: string): Promise<RewindPreview>;
  /** Rewind to `point`: a change like any other, so it syncs, and can be undone. */
  rewind(point: string): Promise<RewindReport>;
  /** The rewind under way's progress, or null with none running. */
  rewindProgress(): Promise<RewindProgress | null>;
  /** The rewinds done, newest first, each with the point that undoes it. */
  rewinds(): Promise<RewindDone[]>;
  /** Images no card uses, on this device. */
  unusedMedia(): Promise<UnusedImages>;
  /** Remove them from this device; returns the bytes freed. */
  removeUnused(): Promise<number>;
  /** Export the library to a file picked in the save panel: its name, or null if cancelled. */
  exportLibrary(): Promise<string | null>;
  /** The daily backups, newest first: the sync folder's, or the library's own. */
  backups(): Promise<BackupInfo[]>;
  /** Restore a backup into a library of its own; the open library is untouched. */
  restoreBackup(id: string): Promise<RestoredLibrary>;
  /** The libraries this device keeps: the main one first. */
  libraries(): Promise<LibraryInfo[]>;
  /** Close the open library and open `id`; the page then reloads to read it afresh. */
  openLibrary(id: string): Promise<void>;
}
