// SPDX-License-Identifier: AGPL-3.0-or-later
// A study session: the pile of prompts to ask, read a page ahead, and every
// answer written behind the screen, one after another, so grading never
// waits on the disk.
import { today } from "../nav/day";
import { CoreError, type CoreApi, type DeckSummary, type Grade, type PromptRef, type Scope, type StudyMode, type StudyPrompt, type StudyQuery } from "../core/api";

/** Prompts read at a time. */
export const PAGE = 20;
/** The next page is read once this many prompts are left to show. */
const AHEAD = 5;
/** A forgotten card comes back after this many others, or last. */
const AGAIN_AFTER = 3;
/** The longest time an answer is said to have taken, as the core stores it. */
const MAX_DURATION_MS = 0xffff_ffff;

/** In the practice modes, right first time is Good; anything else is Again. */
export function practiceGrade(rightFirstTry: boolean): Grade {
  return rightFirstTry ? "good" : "again";
}

export interface SessionSummary {
  /** Cards answered, each once however often it was asked. */
  answered: number;
  /** Cards whose first answer wasn't Again. */
  rightFirstTime: number;
  /** Mastered cards in the session's decks when it began, and once it ended. */
  startMastered: number;
  nowMastered: number;
}

export type Saving = "idle" | "saving" | "failed";

/** One answer, from the screen to the disk. */
interface Write {
  shown: StudyPrompt;
  prompt: PromptRef;
  grade: Grade;
  mode: StudyMode;
  durationMs: number;
  /** The prompt's first answer this session, so counted in the summary. */
  first: boolean;
  rightFirst: boolean;
  /** The copy to ask again, for a forgotten card. */
  again: StudyPrompt | null;
  /** The review, once written: to undo it by. */
  review: string | null;
  /** Undone: then never written, or retracted once written. */
  undone: boolean;
}

/** What goes to the disk, in order. */
type Op = { kind: "review"; write: Write } | { kind: "retract"; write: Write };

const idOf = (prompt: PromptRef) => `${prompt.card}/${prompt.key}`;

function mastered(decks: readonly DeckSummary[], scope: Scope): number {
  return decks.filter((d) => scope.kind === "all" || d.id === scope.deck).reduce((sum, d) => sum + d.mastered, 0);
}

function isGone(error: unknown): boolean {
  return error instanceof CoreError && error.detail.kind === "gone";
}

export class Session {
  readonly #core: CoreApi;
  /** The start of the user's day now, in ms. */
  readonly #day: () => number;
  #began = 0;
  #query: StudyQuery | null = null;
  /** What will be asked, the card on screen first. */
  #queue = $state.raw<StudyPrompt[]>([]);
  /** Skipped for now: asked once everything else is, every page included. */
  #skipped = $state.raw<StudyPrompt[]>([]);
  /** Prompts the session asks that no page has given yet. */
  #unread = $state(0);
  // Reactive, so `done` and `readFailed` change on screen when a page comes back.
  #next = $state.raw<string | null>(null);
  #reading = $state.raw<Promise<void> | null>(null);
  #readFailed = $state(false);
  /** Bumped by `start`, so a page read for an earlier session is dropped. */
  #generation = 0;
  #ops: Op[] = [];
  #pumped: Promise<void> | null = null;
  #finishing: Promise<void> | null = null;
  #saving = $state<Saving>("idle");
  #last = $state.raw<Write | null>(null);
  /** Each prompt answered this session, by id. Bookkeeping only, never shown, so not reactive. */
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- never shown
  #seen = new Set<string>();
  #summary = $state<SessionSummary>({ answered: 0, rightFirstTime: 0, startMastered: 0, nowMastered: 0 });
  #shownAt = 0;

  /** `day` gives the start of today as the clock says now: later pages follow a day that turns mid-session. */
  constructor(core: CoreApi, day: () => number = () => today().getTime()) {
    this.#core = core;
    this.#day = day;
  }

  /** When the session began (`performance.now()`), for how long it took. */
  get began(): number {
    return this.#began;
  }

  /** The prompt on screen, or `null` when there is none (yet, or any more). */
  get current(): StudyPrompt | null {
    return this.#queue[0] ?? null;
  }

  /** Prompts still to be asked, the one on screen and forgotten and skipped ones included. */
  get left(): number {
    return this.#queue.length + this.#skipped.length + this.#unread;
  }

  /** Whether "Skip for now" has something to show instead: another card read, counted or still to be read. */
  get canSkip(): boolean {
    // A page still to come may hold more than was counted (cards added elsewhere).
    return this.#queue.length >= 1 && (this.left >= 2 || this.#next !== null);
  }

  /** Prompts read and waiting, the one on screen included. */
  get ahead(): number {
    return this.#queue.length;
  }

  get done(): boolean {
    return this.#query !== null && this.#queue.length === 0 && this.#skipped.length === 0 && this.#next === null && this.#reading === null;
  }

  /** The next page couldn't be read; "Try again" reads it again. */
  get readFailed(): boolean {
    return this.#readFailed;
  }

  get saving(): Saving {
    return this.#saving;
  }

  get canUndo(): boolean {
    return this.#last !== null;
  }

  get summary(): SessionSummary {
    return this.#summary;
  }

  /**
   * Begin `query`'s session with its first page. Rejects as the core does
   * (a library that can't be read, a bad query), leaving nothing to ask.
   */
  async start(query: StudyQuery): Promise<void> {
    this.#generation += 1;
    this.#query = null;
    this.#queue = [];
    this.#skipped = [];
    this.#unread = 0;
    this.#next = null;
    this.#reading = null;
    this.#readFailed = false;
    this.#last = null;
    this.#seen.clear();
    const [page, decks] = await Promise.all([this.#core.study(query, null, PAGE), this.#core.decks(query.dayStart)]);
    const before = mastered(decks, query.scope);
    this.#summary = { answered: 0, rightFirstTime: 0, startMastered: before, nowMastered: before };
    this.#query = query;
    this.#queue = page.prompts;
    this.#next = page.next;
    this.#unread = page.next === null ? 0 : Math.max(0, (page.total ?? 0) - page.prompts.length);
    this.#shownAt = performance.now();
    this.#began = this.#shownAt;
  }

  /** The next `count` prompts to ask, the one on screen first: a match board's. */
  upcoming(count: number): readonly StudyPrompt[] {
    return this.#queue.slice(0, count);
  }

  /**
   * Grade `shown` (the prompt on screen unless another is given, as a match
   * board answers in any order) and show the next; the answer is written
   * behind. Never waits. A prompt not in the pile is not answered.
   */
  answer(grade: Grade, shown: StudyPrompt | undefined = this.#queue[0]): void {
    const at = shown ? this.#queue.indexOf(shown) : -1;
    const query = this.#query;
    if (!shown || at < 0 || !query) {
      return;
    }
    const id = idOf(shown.view.prompt);
    const first = !this.#seen.has(id);
    const rightFirst = first && grade !== "again";
    if (first) {
      this.#seen.add(id);
      this.#count(1, rightFirst);
    }
    const rest = this.#queue.filter((_, i) => i !== at);
    // A copy, so undoing finds this one and not the card's other place.
    const again = grade === "again" ? { ...shown } : null;
    if (again) {
      rest.splice(Math.min(AGAIN_AFTER, rest.length), 0, again);
    }
    const write: Write = {
      shown,
      prompt: shown.view.prompt,
      grade,
      mode: query.mode,
      durationMs: Math.min(MAX_DURATION_MS, Math.max(0, Math.round(performance.now() - this.#shownAt))),
      first,
      rightFirst,
      again,
      review: null,
      undone: false,
    };
    this.#queue = rest;
    this.#last = write;
    this.#shownAt = performance.now();
    this.#ops.push({ kind: "review", write });
    this.#pump();
    this.#readAhead();
    this.#bringBackSkipped();
    this.#finishIfDone();
  }

  /** Put the last answer back: it is never written, or it is retracted, and its card shows again. */
  undo(): void {
    const write = this.#last;
    if (!write) {
      return;
    }
    this.#last = null;
    write.undone = true;
    if (write.review !== null) {
      this.#ops.push({ kind: "retract", write });
      this.#pump();
    }
    const rest = write.again ? this.#queue.filter((p) => p !== write.again) : this.#queue;
    if (write.again) {
      this.#skipped = this.#skipped.filter((p) => p !== write.again);
    }
    this.#queue = [write.shown, ...rest];
    if (write.first) {
      this.#seen.delete(idOf(write.prompt));
      this.#count(-1, write.rightFirst);
    }
    this.#shownAt = performance.now();
  }

  /** "Skip for now": the card on screen waits until everything else is asked, pages not yet read included. */
  skip(): void {
    const [shown, ...rest] = this.#queue;
    if (!shown || !this.canSkip) {
      return;
    }
    this.#queue = rest;
    this.#skipped = [...this.#skipped, shown];
    this.#shownAt = performance.now();
    this.#readAhead();
    this.#bringBackSkipped();
  }

  /**
   * Once nothing else is left to ask, the skipped cards come back, in the
   * order skipped: when every page is read, or when the next can't be.
   */
  #bringBackSkipped(): void {
    const unreadable = this.#next === null || this.#readFailed;
    if (this.#queue.length === 0 && this.#skipped.length > 0 && unreadable && this.#reading === null) {
      this.#queue = this.#skipped;
      this.#skipped = [];
    }
  }

  /**
   * Set `shown` aside ungraded, with every copy of it still to come: its
   * card was deleted, or changed so it can't be asked this way.
   */
  drop(shown: StudyPrompt | undefined = this.#queue[0]): void {
    if (!shown) {
      return;
    }
    const id = idOf(shown.view.prompt);
    this.#queue = this.#queue.filter((p) => idOf(p.view.prompt) !== id);
    this.#skipped = this.#skipped.filter((p) => idOf(p.view.prompt) !== id);
    // Undoing its last answer would ask it again: set aside means set aside.
    if (this.#last && idOf(this.#last.shown.view.prompt) === id) {
      this.#last = null;
    }
    this.#shownAt = performance.now();
    this.#readAhead();
    this.#bringBackSkipped();
    this.#finishIfDone();
  }

  /**
   * Card `card` was edited: each of its prompts still to come shows as
   * `fresh` has it, where it waits (the queue, the skipped and a forgotten
   * copy alike), and one the edit removed is set aside.
   */
  refreshCard(card: string, fresh: readonly StudyPrompt[]): void {
    // eslint-disable-next-line svelte/prefer-svelte-reactivity -- lives for this call, never shown
    const byKey = new Map(fresh.map((p) => [p.view.prompt.key, p]));
    // Each old prompt's new one: undo finds a forgotten copy by identity.
    // eslint-disable-next-line svelte/prefer-svelte-reactivity -- lives for this call, never shown
    const now = new Map<StudyPrompt, StudyPrompt>();
    const gone: StudyPrompt[] = [];
    const update = (p: StudyPrompt): StudyPrompt => {
      if (p.view.prompt.card !== card) {
        return p;
      }
      const found = byKey.get(p.view.prompt.key);
      if (!found) {
        gone.push(p);
        return p;
      }
      const next = { ...found };
      now.set(p, next);
      return next;
    };
    this.#queue = this.#queue.map(update);
    this.#skipped = this.#skipped.map(update);
    const last = this.#last;
    if (last && last.shown.view.prompt.card === card) {
      const found = byKey.get(last.shown.view.prompt.key);
      last.shown = found ? { ...found } : last.shown;
      last.again = last.again ? (now.get(last.again) ?? last.again) : null;
    }
    for (const p of gone) {
      this.drop(p);
    }
  }

  /** "Try again": write what failed, and read a page that failed. Resolves once that page is read (or fails again). */
  retry(): Promise<void> {
    this.#pump();
    this.#readAhead();
    return this.#reading ?? Promise.resolve();
  }

  /** Resolves once nothing is being written (all written, or a write failed) and the summary is read. */
  async settled(): Promise<void> {
    for (let i = 0; i < 1_000; i += 1) {
      const waiting = this.#pumped ?? this.#finishing;
      if (!waiting) {
        return;
      }
      await waiting;
    }
  }

  #count(by: 1 | -1, rightFirst: boolean): void {
    this.#summary.answered += by;
    if (rightFirst) {
      this.#summary.rightFirstTime += by;
    }
  }

  /** Write what is waiting, in order, one at a time. */
  #pump(): void {
    if (this.#pumped || this.#ops.length === 0) {
      return;
    }
    this.#saving = "saving";
    this.#pumped = this.#write().finally(() => {
      this.#pumped = null;
    });
  }

  async #write(): Promise<void> {
    for (let op = this.#ops[0]; op; op = this.#ops[0]) {
      const { write } = op;
      try {
        if (op.kind === "review" && !write.undone) {
          const { review } = await this.#core.review(write.prompt, write.grade, write.mode, write.durationMs);
          write.review = review;
          if (write.undone) {
            // Undone while it was being written: take it back next.
            this.#ops.splice(1, 0, { kind: "retract", write });
          }
        } else if (op.kind === "retract" && write.review !== null) {
          await this.#core.retract(write.review);
        }
      } catch (error) {
        if (!isGone(error)) {
          this.#saving = "failed";
          return;
        }
        if (op.kind === "review") {
          this.#dropped(write);
        }
      }
      this.#ops.shift();
    }
    this.#saving = "idle";
  }

  /** A card deleted, or a prompt no longer asked, since it was shown: forget its answer. */
  #dropped(write: Write): void {
    if (write.again) {
      this.#queue = this.#queue.filter((p) => p !== write.again);
      this.#skipped = this.#skipped.filter((p) => p !== write.again);
    }
    if (write.first && !write.undone) {
      this.#count(-1, write.rightFirst);
    }
    if (this.#last === write) {
      this.#last = null;
    }
    this.#bringBackSkipped();
    this.#finishIfDone();
  }

  /** Read the next page once few prompts are left. */
  #readAhead(): void {
    const query = this.#query;
    const after = this.#next;
    if (!query || after === null || this.#reading || this.#queue.length > AHEAD) {
      return;
    }
    const generation = this.#generation;
    this.#readFailed = false;
    this.#reading = this.#core
      .study({ ...query, dayStart: this.#day() }, after, PAGE)
      .then((page) => {
        if (generation !== this.#generation) {
          return;
        }
        this.#next = page.next;
        // A counted page says what's left now, so cards deleted meanwhile drop out.
        const left = page.total ?? this.#unread;
        this.#unread = page.next === null ? 0 : Math.max(0, left - page.prompts.length);
        this.#queue = [...this.#queue, ...page.prompts];
      })
      .catch(() => {
        // Read again on the next answer, or on "Try again".
        if (generation === this.#generation) {
          this.#readFailed = true;
        }
      })
      .finally(() => {
        if (generation === this.#generation) {
          this.#reading = null;
          this.#bringBackSkipped();
          this.#finishIfDone();
        }
      });
  }

  /** Once the last card is answered and written, read how many are mastered now. */
  #finishIfDone(): void {
    const query = this.#query;
    if (!query || !this.done || this.#finishing) {
      return;
    }
    const generation = this.#generation;
    this.#finishing = (async () => {
      await this.#pumped;
      const decks = await this.#core.decks(this.#day()).catch(() => null);
      if (decks && generation === this.#generation) {
        this.#summary.nowMastered = mastered(decks, query.scope);
      }
    })().finally(() => {
      this.#finishing = null;
    });
  }
}
