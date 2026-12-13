// SPDX-License-Identifier: AGPL-3.0-or-later
// A study session: the pile of prompts to ask, read a page ahead, and every
// answer handed to the core's write queue, one after another, so grading
// never waits on the disk.
import { todayHere } from "../nav/day";
import { answersWaiting, type Waiting, type CoreApi, type Day, type DeckSummary, type Grade, type PromptRef, type Scope, type StudyMode, type StudyPrompt, type StudyQuery, type Today } from "../core/api";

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

/** Why a session ended before the day was shown to be done: at Cards per session, or with the day unread. */
export type EndedEarly = "limit" | "unread";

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
  /** The answer's ticket, once queued: to undo it by. */
  ticket: string | null;
  /** Undone: then never queued, or retracted once queued. */
  undone: boolean;
}

/** What goes to the core's queue, in order. */
type Op = { kind: "review"; write: Write } | { kind: "retract"; write: Write } | { kind: "retry" };

const idOf = (prompt: PromptRef) => `${prompt.card}/${prompt.key}`;

/**
 * Asks the core with today's day: `ask` is given today, and when the core
 * refuses the zone, once more on the day the library then falls back to.
 * The library's `askToday`, shared by every read a session makes.
 */
export type OnToday = <T>(ask: (day: Day) => Promise<T>) => Promise<T>;

/** Today in the device's zone, asked once: for a session with no library behind it. */
const here: OnToday = (ask) => ask(todayHere());

/** Cards mastered in `scope`: a deck's own and every deck's inside it (decision 112). */
function mastered(decks: readonly DeckSummary[], scope: Scope): number {
  if (scope.kind === "all") {
    return decks.reduce((sum, d) => sum + d.mastered, 0);
  }
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- lives for this count, never shown
  const inside = new Map<string, DeckSummary[]>();
  for (const d of decks) {
    if (d.parent !== null) inside.set(d.parent, [...(inside.get(d.parent) ?? []), d]);
  }
  let sum = 0;
  const stack = decks.filter((d) => d.id === scope.deck);
  for (let next = stack.pop(); next; next = stack.pop()) {
    sum += next.mastered;
    stack.push(...(inside.get(next.id) ?? []));
  }
  return sum;
}

/**
 * Whether `today` offered anything in `scope` beyond what the session holds. A deck's offered prompts are counted
 * by deck only, and what the session holds is answered by then, so the offer leaves it out.
 */
function offeredThen(today: Today, scope: Scope, holding: readonly PromptRef[]): boolean {
  if (scope.kind === "deck") {
    return today.byDeck.some(([deck, n]) => deck === scope.deck && n > 0);
  }
  const held = new Set(holding.map(idOf));
  return today.offered.some((p) => !held.has(idOf(p)));
}

export class Session {
  readonly #core: CoreApi;
  /** Asks the core on the user's day now, with the library's fallback for a zone it refuses. */
  readonly #onToday: OnToday;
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
  /** Answers that can't be saved yet, when the next read waits for them: it would offer them again. */
  #waiting = $state.raw<Waiting | null>(null);
  /** Bumped by `start`, so a page read for an earlier session is dropped. */
  #generation = 0;
  #ops: Op[] = [];
  #pumped: Promise<void> | null = null;
  /** Calls handed to the core so far, so a watch knows whether its answer is out of date. */
  #sent = 0;
  /** Asking the core how its queue stands, until it is written or a write fails. */
  #watching: Promise<void> | null = null;
  /** Each answer queued and not yet known written, by ticket. Bookkeeping only, never shown. */
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- never shown
  #byTicket = new Map<string, Write>();
  #finishing: Promise<void> | null = null;
  #saving = $state<Saving>("idle");
  #last = $state.raw<Write | null>(null);
  /** Each prompt answered this session, by id. Bookkeeping only, never shown, so not reactive. */
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- never shown
  #seen = new Set<string>();
  /** Each prompt a page gave this session, by id: today's later pages leave them out. Bookkeeping only. */
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- never shown
  #given = new Map<string, PromptRef>();
  /** The most cards the whole session asks, as chosen when it began; `null` for no limit. */
  #cards: number | null = null;
  /** Undos so far: a read of the day that an Undo overtook doesn't count as reading it. */
  #undos = 0;
  /** Reading the day when the cards ran out failed, so whether it is done is unknown. */
  #dayUnread = false;
  #summary = $state<SessionSummary>({ answered: 0, rightFirstTime: 0, startMastered: 0, nowMastered: 0 });
  #finishedOn = $state<number | null>(null);
  #shownAt = 0;
  /** While the document is out of sight, when it went: the clock is paused from then. */
  #hiddenAt: number | null = null;
  /** Whether today's time has been checked since today's offer last ran out; set from the start with no daily time. */
  #checkedTime = false;
  /** The time check waited for answers that couldn't be saved: "Try again" checks it again. */
  #timeWaits = false;
  /** Today's time was checked once more after its offer came back empty with minutes left; it isn't again. */
  #checkedAgain = false;
  #note = $state<string | null>(null);

  /**
   * `onToday` asks on today as the clock says now: later pages follow a day
   * that turns mid-session, and a zone the core refuses mid-session (a
   * flight, say) falls back as the library does.
   */
  constructor(core: CoreApi, onToday: OnToday = here) {
    this.#core = core;
    this.#onToday = onToday;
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
    return this.#query !== null && this.#queue.length === 0 && this.#skipped.length === 0 && this.#next === null && this.#reading === null && this.#waiting === null;
  }

  /**
   * Why it ended before the day was shown to be done, or `null`: given as many cards as Cards per session allows
   * (Home offers any rest), or unable to read the day when its cards ran out.
   */
  get endedEarly(): EndedEarly | null {
    if (this.#cards !== null && this.#given.size >= this.#cards) {
      return "limit";
    }
    return this.#dayUnread ? "unread" : null;
  }

  /** The next page couldn't be read; "Try again" reads it again. */
  get readFailed(): boolean {
    return this.#readFailed;
  }

  /** While the next read waits for answers that can't be saved yet: how many. "Try again" saves them, then reads. */
  get waiting(): Waiting | null {
    return this.#waiting;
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
   * The date the session finished on (days since 1970), as the core counted
   * it when the summary was read at the end; `null` until then, or when that
   * read failed.
   */
  get finishedOn(): number | null {
    return this.#finishedOn;
  }

  /** Said once, over the next card, when the session goes on past the daily time. */
  get note(): string | null {
    return this.#note;
  }

  /**
   * Begin `query`'s session with its first page. Rejects as the core does
   * (a library that can't be read, a bad query), leaving nothing to ask.
   */
  async start(query: StudyQuery): Promise<void> {
    const generation = ++this.#generation;
    this.#query = null;
    this.#queue = [];
    this.#skipped = [];
    this.#unread = 0;
    this.#next = null;
    this.#reading = null;
    this.#readFailed = false;
    this.#waiting = null;
    this.#timeWaits = false;
    this.#last = null;
    this.#seen.clear();
    this.#given.clear();
    this.#cards = query.cards;
    this.#dayUnread = false;
    this.#checkedAgain = false;
    this.#note = null;
    this.#finishedOn = null;
    const offered = query.mode === "flip" && (query.ask ?? "today") === "today";
    const read = await Promise.all([
      this.#core.study(query, null, PAGE),
      this.#core.decks(query.day),
      offered ? this.#core.today(query.day) : null,
    ]).catch((error: unknown) => {
      // Begun again meanwhile: why this one failed is its own no longer.
      if (generation !== this.#generation) {
        return null;
      }
      throw error;
    });
    // Begun again meanwhile: that start's session stands.
    if (read === null || generation !== this.#generation) {
      return;
    }
    const [page, decks, today] = read;
    // Only today's offer, with a daily time, can run out before the time does.
    this.#checkedTime = today?.budgetMs === null || today?.budgetMs === undefined || today.holidayUntil !== null;
    const before = mastered(decks.decks, query.scope);
    this.#summary = { answered: 0, rightFirstTime: 0, startMastered: before, nowMastered: before };
    this.#query = query;
    this.#give(page.prompts);
    this.#queue = page.prompts;
    this.#next = page.next;
    this.#unread = page.next === null ? 0 : Math.max(0, (page.total ?? 0) - page.prompts.length);
    this.#show();
    this.#began = this.#shownAt;
    this.#whenTodayRunsOut();
  }

  /** The next `count` prompts to ask, the one on screen first: a match board's. */
  upcoming(count: number): readonly StudyPrompt[] {
    return this.#queue.slice(0, count);
  }

  /**
   * Pause the shown prompt's clock while the document is out of sight (another app, a locked phone): time away
   * isn't an answer's. Call what it returns to stop.
   */
  watchSight(): () => void {
    const seen = () => {
      const now = performance.now();
      if (document.visibilityState === "hidden") {
        this.#hiddenAt ??= now;
      } else if (this.#hiddenAt !== null) {
        this.#shownAt += now - this.#hiddenAt;
        this.#hiddenAt = null;
      }
    };
    seen();
    document.addEventListener("visibilitychange", seen);
    return () => {
      document.removeEventListener("visibilitychange", seen);
      // The time away so far stays out; from now the clock runs.
      if (this.#hiddenAt !== null) {
        this.#shownAt += performance.now() - this.#hiddenAt;
        this.#hiddenAt = null;
      }
    };
  }

  /** The time the prompt on screen has been in sight. */
  #inSight(): number {
    const now = performance.now();
    return now - this.#shownAt - (this.#hiddenAt === null ? 0 : now - this.#hiddenAt);
  }

  /** A prompt is shown now: its clock starts, paused if out of sight. */
  #show(): void {
    this.#shownAt = performance.now();
    if (this.#hiddenAt !== null) {
      this.#hiddenAt = this.#shownAt;
    }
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
      durationMs: Math.min(MAX_DURATION_MS, Math.max(0, Math.round(this.#inSight()))),
      first,
      rightFirst,
      again,
      ticket: null,
      undone: false,
    };
    this.#queue = rest;
    this.#last = write;
    this.#note = null;
    this.#show();
    if (this.#saving === "failed") {
      // The next answer tries again, first things first.
      this.#ops.push({ kind: "retry" });
    }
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
    this.#undos += 1;
    if (write.ticket !== null) {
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
    this.#show();
  }

  /** "Skip for now": the card on screen waits until everything else is asked, pages not yet read included. */
  skip(): void {
    const [shown, ...rest] = this.#queue;
    if (!shown || !this.canSkip) {
      return;
    }
    this.#queue = rest;
    this.#skipped = [...this.#skipped, shown];
    this.#show();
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
    this.#show();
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

  /**
   * "Try again": write what failed, and read a page that failed. Resolves
   * once that page is read (or fails again). A read that waited for
   * answers is read once they are handed back to be written.
   */
  async retry(): Promise<void> {
    const waited = this.#waiting !== null;
    if (this.#saving === "failed" || waited) {
      this.#ops.push({ kind: "retry" });
    }
    this.#pump();
    if (waited) {
      // Calls sent together may arrive in any order: the read follows the retry.
      while (this.#pumped) {
        await this.#pumped;
      }
      if (this.#timeWaits) {
        // Today's time, checked when the offer ran out, is checked again.
        this.#timeWaits = false;
        this.#checkedTime = false;
        this.#finishIfDone();
      }
    }
    this.#readAhead();
    await this.#reading;
  }

  /** Resolves once nothing is being written (all written, or a write failed) and the summary is read. */
  async settled(): Promise<void> {
    for (let i = 0; i < 1_000; i += 1) {
      const waiting = this.#pumped ?? this.#watching ?? this.#finishing;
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

  /**
   * Hand what is waiting to the core's queue, in order: each call is sent
   * once the one before it is queued, since calls sent together may arrive
   * in any order. Then watch the queue until it is written.
   */
  #pump(): void {
    if (this.#pumped || this.#ops.length === 0) {
      return;
    }
    this.#saving = "saving";
    this.#pumped = this.#send().finally(() => {
      this.#pumped = null;
      this.#watch();
    });
  }

  async #send(): Promise<void> {
    for (let op = this.#ops[0]; op; op = this.#ops[0]) {
      try {
        if (op.kind === "retry") {
          await this.#core.retryWrites();
        } else if (op.kind === "review" && !op.write.undone) {
          const { write } = op;
          const { ticket } = await this.#core.review(write.prompt, write.grade, write.mode, write.durationMs);
          write.ticket = ticket;
          this.#byTicket.set(ticket, write);
          if (write.undone) {
            // Undone while it was being queued: take it back next.
            this.#ops.splice(1, 0, { kind: "retract", write });
          }
        } else if (op.kind === "retract" && op.write.ticket !== null) {
          await this.#core.retract(op.write.ticket);
        }
      } catch {
        // The core refused to queue it; "Try again" sends it again.
        this.#saving = "failed";
        return;
      }
      this.#ops.shift();
      this.#sent += 1;
    }
  }

  /** Ask how the core's queue stands until it is written, or a write fails; drop answers whose card went. */
  #watch(): void {
    if (this.#watching) {
      return;
    }
    let sent = this.#sent;
    this.#watching = (async () => {
      for (;;) {
        sent = this.#sent;
        let state;
        try {
          state = await this.#core.settleWrites();
        } catch {
          this.#saving = "failed";
          return;
        }
        for (const ticket of state.gone) {
          const write = this.#byTicket.get(ticket);
          this.#byTicket.delete(ticket);
          if (write) {
            this.#dropped(write);
          }
        }
        if (this.#pumped) {
          await this.#pumped;
        }
        if (sent !== this.#sent) {
          // More was handed over meanwhile: this answer is out of date.
          continue;
        }
        if (this.#ops.length > 0) {
          // The core refused to queue the next: that failure stands.
          return;
        }
        if (state.failed !== null) {
          this.#saving = "failed";
          return;
        }
        if (!state.saving) {
          this.#saving = "idle";
          this.#byTicket.clear();
          return;
        }
      }
    })().finally(() => {
      this.#watching = null;
      // Something handed over as this watch ended is watched afresh.
      if (sent !== this.#sent && !this.#pumped) {
        this.#watch();
      }
    });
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
  /** Notes what a page gave. */
  #give(prompts: StudyPrompt[]): void {
    for (const p of prompts) this.#given.set(idOf(p.view.prompt), p.view.prompt);
  }

  /**
   * Every prompt the session holds, so today's offer leaves it out: each a page gave (answered, waiting, skipped or
   * set aside; an answer may not have reached the core yet), and anything waiting here.
   */
  #holding(): PromptRef[] {
    // eslint-disable-next-line svelte/prefer-svelte-reactivity -- built and sent at once
    const holding = new Map(this.#given);
    for (const p of [...this.#queue, ...this.#skipped]) holding.set(idOf(p.view.prompt), p.view.prompt);
    return [...holding.values()];
  }

  #readAhead(): void {
    const query = this.#query;
    const after = this.#next;
    if (!query || after === null || this.#reading || this.#queue.length > AHEAD) {
      return;
    }
    const generation = this.#generation;
    this.#readFailed = false;
    this.#reading = this.#onToday((day) => this.#core.study({ ...query, day, holding: this.#holding() }, after, PAGE))
      .then((page) => {
        if (generation !== this.#generation) {
          return;
        }
        this.#next = page.next;
        this.#waiting = null;
        // A counted page says what's left now, so cards deleted meanwhile drop out.
        const left = page.total ?? this.#unread;
        this.#unread = page.next === null ? 0 : Math.max(0, left - page.prompts.length);
        this.#give(page.prompts);
        this.#queue = [...this.#queue, ...page.prompts];
      })
      .catch((error: unknown) => {
        // Read again on the next answer, or on "Try again".
        if (generation === this.#generation) {
          this.#readFailed = true;
          this.#waiting = answersWaiting(error);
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

  /**
   * Today's offer has run out: once every answer has reached the core, read the day again as of now. With minutes
   * left, carry on with what today's offer gives now, leaving out what the session holds (decision 109), and check
   * again when that runs out. With the time used up, say so and go on with everything due (decision 94's "Keep
   * going"). With neither, nothing is due and the session ends. Either read asks only for the room the session's card
   * limit has left, so the session never asks more than it was started with: once it is reached, the session ends
   * and Home offers the rest.
   */
  #whenTodayRunsOut(): void {
    const query = this.#query;
    const ranOut = this.#queue.length === 0 && this.#skipped.length === 0 && this.#next === null && this.#reading === null;
    if (!query || query.mode !== "flip" || (query.ask ?? "today") !== "today" || this.#checkedTime || !ranOut) {
      return;
    }
    // A fresh read counts its limit from nothing, so it is given only what is left of the session's.
    const room = this.#cards === null ? null : this.#cards - this.#given.size;
    if (room !== null && room <= 0) {
      return;
    }
    this.#checkedTime = true;
    this.#readFailed = false;
    this.#waiting = null;
    const generation = this.#generation;
    const undos = this.#undos;
    // The day was read and its minutes are used: done for the day, whatever reading on past them does.
    let timeUsed = false;
    this.#reading = (async () => {
      // The core counts the time of answers in its queue: hand it the last ones first.
      while (this.#pumped) {
        await this.#pumped;
      }
      const { day, today } = await this.#onToday(async (day) => ({ day, today: await this.#core.today(day) }));
      if (generation !== this.#generation || today.budgetMs === null || today.holidayUntil !== null) {
        return;
      }
      const timeLeft = today.minutesLeft !== 0;
      timeUsed = !timeLeft;
      const more: StudyQuery = { ...query, day, cards: room, ...(timeLeft ? {} : { ask: "allDue" as const }) };
      const page = await this.#core.study({ ...more, holding: this.#holding() }, null, PAGE);
      if (generation !== this.#generation) {
        return;
      }
      if (page.prompts.length === 0) {
        if (this.#undos !== undos) {
          // Empty because Undo put back a card the offer still holds: the day is read again once it is answered,
          // even if it already has been.
          this.#checkedTime = false;
        } else if (timeLeft && offeredThen(today, query.scope, this.#holding()) && !this.#checkedAgain) {
          // The day's read offered more, but its page nothing: answers from another device may have used the minutes
          // between the two reads. The day is read once more, to say so and keep going if they did.
          this.#checkedAgain = true;
          this.#checkedTime = false;
        }
        return;
      }
      this.#checkedAgain = false;
      this.#query = more;
      this.#give(page.prompts);
      // What today's offer gives now runs out in turn: its time is checked again then.
      this.#checkedTime = !timeLeft;
      // A card put back by Undo while this was read stays first, and once.
      // eslint-disable-next-line svelte/prefer-svelte-reactivity -- never shown
      const kept = new Set(this.#queue.map((p) => idOf(p.view.prompt)));
      this.#queue = [...this.#queue, ...page.prompts.filter((p) => !kept.has(idOf(p.view.prompt)))];
      this.#next = page.next;
      this.#unread = page.next === null ? 0 : Math.max(0, (page.total ?? 0) - page.prompts.length);
      if (!timeLeft) {
        this.#note = `That's your ${String(Math.round(today.budgetMs / 60_000))} minutes. Keep going if you like.`;
      }
      if (kept.size === 0) {
        this.#show();
      }
    })()
      .catch((error: unknown) => {
        // A read that fails leaves the session done, as today's offer is, without knowing the day is;
        // one that waits for answers is read again on "Try again".
        if (generation !== this.#generation) {
          return;
        }
        const waiting = answersWaiting(error);
        if (waiting !== null) {
          this.#timeWaits = true;
          this.#readFailed = true;
          this.#waiting = waiting;
        } else if (this.#undos !== undos) {
          // Undo put back a card while the day was read: it is read again once that card is answered.
          this.#checkedTime = false;
        } else if (!timeUsed) {
          this.#dayUnread = true;
        }
      })
      .finally(() => {
        if (generation === this.#generation) {
          this.#reading = null;
          this.#finishIfDone();
        }
      });
  }

  /** Once the last card is answered and written, read how many are mastered now. */
  #finishIfDone(): void {
    this.#whenTodayRunsOut();
    const query = this.#query;
    if (!query || !this.done || this.#finishing) {
      return;
    }
    const generation = this.#generation;
    // Finishing again, after an undo, finishes on the day it is then.
    this.#finishedOn = null;
    this.#finishing = (async () => {
      await this.#pumped;
      await this.#watching;
      const read = await this.#onToday((day) => this.#core.decks(day)).catch(() => null);
      if (read && generation === this.#generation) {
        this.#summary.nowMastered = mastered(read.decks, query.scope);
        this.#finishedOn = read.day.localDay;
      }
    })().finally(() => {
      this.#finishing = null;
    });
  }
}
