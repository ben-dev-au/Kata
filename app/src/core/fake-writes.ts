// SPDX-License-Identifier: AGPL-3.0-or-later
// The made-up core's write queue, as the real one in Rust: answers, undos
// and card edits are queued at once and written in order behind the page,
// an edit half a second after its last change. A fault that will always
// fail drops the item; a disk fault stops the queue until it is retried.
import { CoreError, EDIT_DELAY_MS, isGone, type NotAppliedWhy, type CardEdit, type EditOutcome, type Grade, type OpeningNotice, type PromptRef, type SettledEdit, type StudyMode, type Unsaved, type WriteState } from "./api";

/** How the queue writes each item; each throws a `CoreError` as the core would. */
export interface Writer {
  /** Record an answer given at `at`; the review's id. */
  review(prompt: PromptRef, grade: Grade, mode: StudyMode, durationMs: number, at: number): string;
  retract(review: string): void;
  edit(card: string, seen: string, edit: CardEdit): EditOutcome;
  /** How long each write takes, in ms. */
  delay(): number;
}

type Entry =
  | { kind: "review"; ticket: string; prompt: PromptRef; grade: Grade; mode: StudyMode; durationMs: number; at: number }
  /** `review` once the answer undone is known written, as one kept from quitting may be. */
  | { kind: "retract"; ticket: string; review?: string }
  /** `by`, for an edit kept from quitting, names the editor that made it, if its session named one. */
  | { kind: "edit"; card: string; editor: string; number: number; seen: string; edit: CardEdit; readyAt: number; by?: string };

/**
 * `kept` marks a write kept from quitting last time, naming the session
 * that kept it: the page never had its ticket, and it pairs only with
 * writes that session kept.
 */
type Item = Entry & { seq: number; kept?: string };

/**
 * A write kept from quitting anyway, as it would be written: the made-up
 * library's stand-in for the core's file, handed to the next one. `batch`
 * names the session that queued it, as the core's file keeps each
 * session's writes apart: an undo finds its answer, and an edit the one
 * before it from the same read, only within one session's.
 */
export type KeptWrite = { batch: string } & (
  | { kind: "review"; ticket: string; prompt: PromptRef; grade: Grade; mode: StudyMode; durationMs: number; at: number }
  | { kind: "retract"; ticket: string; review: string | null }
  /** `editor` names who made it: without one, as a core's file from before editors were kept, it is taken as its own editor's. */
  | { kind: "edit"; card: string; seen: string; edit: CardEdit; editor?: string }
);

/** Where an edit kept from quitting is kept aside when another change stood against it. */
export const NOT_APPLIED_FILE = "unsaved-writes.not-applied.json";

/** A card as a person knows it, as the core names it: its front's first line, cut short. */
function named(front: string): string {
  const line = front.split("\n").map((l) => l.trim()).find((l) => l !== "") ?? "";
  const chars = [...line];
  return chars.length > 80 ? `${chars.slice(0, 80).join("")}…` : line;
}

/** Why an edit wasn't written, as the core says it, or `null` if it was. For an edit, `gone` is the deck it moves the card to. */
function notApplied(value: string | EditOutcome | null, error: unknown): NotAppliedWhy | null {
  if (error !== null) {
    return isGone(error) ? "deckDeleted" : null;
  }
  if (typeof value !== "object" || value === null) {
    return null;
  }
  return value.kind === "changedElsewhere" ? "changedElsewhere" : value.kind === "gone" ? "cardDeleted" : null;
}

/**
 * The label edits kept from quitting are written under: their editors are
 * gone. No editor's own label can name it, so no live editor's lookup
 * finds them.
 */
const KEPT_EDITOR = "#kept";

/** One of this queue's own writes of a card: the stamp it replaced, the editor that made it, and which fields it set. */
interface OwnWrite {
  from: string;
  editor: string;
  fields: string[];
}

interface CardRecord {
  /** Each editor's last edit written and what came of it, the editor heard from last at the end. */
  settled: Map<string, SettledEdit>;
  /** This queue's own writes of the card, oldest first, and the stamp the last gave. */
  ours: OwnWrite[];
  current: string | null;
}

/** Which fields an edit sets. */
function fieldsOf(edit: CardEdit): string[] {
  return Object.entries(edit)
    .filter(([, value]) => value !== undefined)
    .map(([name]) => name);
}

/** Whether `edit` sets any of the fields `changed` names. */
function overlaps(edit: CardEdit, changed: readonly string[]): boolean {
  return fieldsOf(edit).some((field) => changed.includes(field));
}

const SETTLE_PATIENCE_MS = 5_000;

/** Editors of one card whose last result is remembered: far more than can be open on it at once. */
const EDITORS_KEPT = 64;

/** A disk or busy fault: the item waits for a retry. */
function waits(error: unknown): error is CoreError {
  return error instanceof CoreError && (error.detail.kind === "failed" || error.detail.kind === "openFailed");
}

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

const sleep = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

export class FakeWrites {
  readonly #writer: Writer;
  #items: Item[] = [];
  #seq = 0;
  /** Items before this are written now, waiting edits included. */
  #urgent = 0;
  #inFlight = false;
  #failed: string | null = null;
  #gone: string[] = [];
  readonly #reviews = new Map<string, string>();
  #tickets = 0;
  #edits = 0;
  readonly #cards = new Map<string, CardRecord>();
  readonly #listeners = new Set<() => void>();
  #running = false;
  /** The app is quitting: nothing more is queued, and only a drain writes, as the core's writer stops then. */
  #closed = false;
  /** A drain is writing what is queued. */
  #draining = false;
  /** Wakes the writer from waiting on an edit's half second. */
  #wake: (() => void) | null = null;
  /** Names a card by its front, deleted or not, for a kept edit not written. */
  #frontOf: (card: string) => string = () => "";
  /** What writing the writes kept last time found once opening was past, for the page once they are all written. */
  #keptFound: OpeningNotice[] = [];
  /** This session's writes, as kept on quitting anyway. */
  readonly #batch = crypto.randomUUID();

  constructor(writer: Writer) {
    this.#writer = writer;
  }

  /** Nothing is queued. */
  get empty(): boolean {
    return this.#items.length === 0;
  }

  review(prompt: PromptRef, grade: Grade, mode: StudyMode, durationMs: number): string {
    this.#open();
    const ticket = String(this.#tickets);
    this.#tickets += 1;
    // Held as given now, as the core holds its own copy: the caller may reuse its object.
    this.#push({ kind: "review", ticket, prompt: { card: prompt.card, key: prompt.key }, grade, mode, durationMs, at: Date.now() });
    return ticket;
  }

  retract(ticket: string): void {
    this.#open();
    if (!/^[0-9]{1,20}$/.test(ticket)) {
      throw new CoreError({ kind: "badInput", message: `not a ticket: ${JSON.stringify(ticket.slice(0, 24))}` });
    }
    this.#push({ kind: "retract", ticket });
  }

  /**
   * Queue `editor`'s edit; a newer one from the same editor and `seen`
   * replaces one still waiting, unless an answer or another editor's edit
   * of the card was queued after it. Its number.
   */
  editLater(card: string, editor: string, seen: string, given: CardEdit): number {
    this.#open();
    const number = this.#edits;
    this.#edits += 1;
    const readyAt = Date.now() + EDIT_DELAY_MS;
    // Held as given now, as the core holds its own copy: the caller may reuse its object.
    const edit = given.choices === undefined ? { ...given } : { ...given, choices: [...given.choices] };
    const at = this.#lastEdit(card, editor);
    // Only this editor's edit from the same read, with nothing queued after
    // it that it would jump: an answer it followed, or another editor's
    // edit of the card. Nor is it checked against another read's stamp.
    const replaceable =
      at >= 0 && !(at === 0 && this.#inFlight) && !this.#items.slice(at + 1).some((i) => i.kind !== "edit" || i.card === card);
    const waiting = replaceable ? this.#items[at] : undefined;
    if (waiting?.kind === "edit" && waiting.seen === seen) {
      this.#items[at] = { ...waiting, number, edit, readyAt };
      this.#changed();
    } else {
      this.#push({ kind: "edit", card, editor, number, seen, edit, readyAt });
    }
    return number;
  }

  async settle(): Promise<WriteState> {
    const saving = () => this.#items.some((i) => i.kind !== "edit");
    await this.#until(() => !saving() || this.#failed !== null, SETTLE_PATIENCE_MS);
    const gone = this.#gone;
    this.#gone = [];
    return { saving: saving(), failed: this.#failed, gone };
  }

  /** Once `editor`'s edits of the card are written, what came of its last; another editor's results are never told. */
  async settleEdit(card: string, editor: string): Promise<SettledEdit | null> {
    const queued = () => this.#items.some((i) => i.kind === "edit" && i.card === card && i.editor === editor);
    await this.#until(() => this.#failed !== null || !queued());
    // The editor's own state first: a write failing after its edits were
    // written is no fault of theirs.
    if (this.#failed !== null && queued()) {
      throw new CoreError({ kind: "failed", message: this.#failed });
    }
    return this.#cards.get(card)?.settled.get(editor) ?? null;
  }

  flushEdit(card: string, editor: string): Promise<SettledEdit | null> {
    const last = this.#items[this.#lastEdit(card, editor)];
    if (last) {
      this.#urgent = Math.max(this.#urgent, last.seq + 1);
      this.#changed();
    }
    return this.settleEdit(card, editor);
  }

  /**
   * Drop `editor`'s queued edits of the card, for leaving without saving:
   * another editor's edits of the card stay. One being written now is not
   * stopped. A failed head dropped leaves nothing failed, and the writer
   * goes on to what was behind it.
   */
  discardEdit(card: string, editor: string): void {
    const head = this.#items[0];
    const dropped = (item: Item) => item.kind === "edit" && item.card === card && item.editor === editor;
    this.#items = this.#items.filter((item, at) => !dropped(item) || (at === 0 && this.#inFlight));
    if (this.#items[0] !== head) {
      this.#failed = null;
    }
    // The editor is leaving: what came of its edits is told no more.
    this.#cards.get(card)?.settled.delete(editor);
    this.#changed();
    this.#run();
  }

  /** Try the failed head again. Once quitting, only a drain writes it: trying the quit again drains. */
  retry(): void {
    this.#failed = null;
    this.#changed();
    if (!this.#closed) {
      this.#run();
    }
  }

  /**
   * Once everything queued before now is written (waiting edits at once),
   * or a write has failed: `null`, or the fault it stopped at. `retry`
   * tries a failed head again first, as a direct write does. Without
   * `kept`, the writes kept last time still waiting are not waited for,
   * though this session's queued behind them still are.
   */
  async caughtUp(retry = false, kept = true): Promise<string | null> {
    const target = this.#seq;
    const reached = () => ((kept ? this.#items[0] : this.#items.find((item) => item.kept === undefined))?.seq ?? Infinity) >= target;
    if (reached()) {
      return null;
    }
    this.#urgent = Math.max(this.#urgent, target);
    if (retry) {
      this.retry();
    } else {
      this.#changed();
    }
    await this.#until(() => reached() || this.#failed !== null);
    return reached() ? null : this.#failed;
  }

  /** Quitting: nothing more is queued. */
  close(): void {
    this.#closed = true;
  }

  /** What is still queued, by kind. */
  unsaved(): Unsaved {
    const count = (kind: Entry["kind"]) => this.#items.filter((i) => i.kind === kind).length;
    return { answers: count("review"), edits: count("edit"), undos: count("retract") };
  }

  /**
   * Take everything still queued, in order, as it would be written, to keep
   * until the next open: once no write is under way, so none can still
   * write what is kept.
   */
  async keep(): Promise<KeptWrite[]> {
    this.#closed = true;
    await this.#until(() => !this.#inFlight);
    const kept = this.#items.map((item): KeptWrite => {
      const batch = item.kept ?? this.#batch;
      switch (item.kind) {
        case "review":
          return { batch, kind: "review", ticket: item.ticket, prompt: item.prompt, grade: item.grade, mode: item.mode, durationMs: item.durationMs, at: item.at };
        case "retract":
          return { batch, kind: "retract", ticket: item.ticket, review: item.review ?? this.#reviews.get(item.ticket) ?? null };
        case "edit": {
          const editor = item.kept === undefined ? item.editor : item.by;
          const write = { batch, kind: "edit" as const, card: item.card, seen: this.#seenFor(item), edit: item.edit };
          return editor === undefined ? write : { ...write, editor };
        }
      }
    });
    this.#items = [];
    this.#failed = null;
    this.#changed();
    return kept;
  }

  /**
   * Write what quitting anyway kept, in order, now: before anything else
   * reads or writes. A fault that keeps an item (a busy disk) leaves it and
   * what follows at the head of the queue, written before anything queued
   * later, once tried again, and the person hears they are still being
   * saved. Returns what the person should hear of: that, and a kept edit
   * that wasn't written, kept aside as the core keeps it, named by its
   * card's front from `frontOf`, deleted or not.
   */
  replay(kept: readonly KeptWrite[], frontOf: (card: string) => string): OpeningNotice[] {
    this.#frontOf = frontOf;
    const notices: OpeningNotice[] = [];
    // Tickets in this queue's own numbering, so a later answer can't meet a
    // kept one's; each session numbered its own, so a ticket is known by its batch.
    const tickets = new Map<string, string>();
    const ticketFor = (batch: string, old: string): string => {
      const key = `${batch}/${old}`;
      const known = tickets.get(key);
      if (known !== undefined) {
        return known;
      }
      const ticket = String(this.#tickets);
      this.#tickets += 1;
      tickets.set(key, ticket);
      return ticket;
    };
    const items = kept.map((write): Item => {
      const seq = this.#seq;
      this.#seq += 1;
      const kept = write.batch;
      if (write.kind === "edit") {
        const number = this.#edits;
        this.#edits += 1;
        const item: Item = { kind: "edit", card: write.card, editor: KEPT_EDITOR, number, seen: write.seen, edit: write.edit, readyAt: 0, seq, kept };
        return write.editor === undefined ? item : { ...item, by: write.editor };
      }
      if (write.kind === "retract") {
        const ticket = ticketFor(kept, write.ticket);
        return write.review === null ? { kind: "retract", ticket, seq, kept } : { kind: "retract", ticket, review: write.review, seq, kept };
      }
      return { kind: "review", ticket: ticketFor(kept, write.ticket), prompt: write.prompt, grade: write.grade, mode: write.mode, durationMs: write.durationMs, at: write.at, seq, kept };
    });
    for (const [at, item] of items.entries()) {
      let value: string | EditOutcome | null = null;
      let error: unknown = null;
      try {
        value = this.#writeOne(item);
      } catch (caught) {
        error = caught;
      }
      if (error !== null && waits(error)) {
        this.#items.unshift(...items.slice(at));
        this.#failed = messageOf(error);
        notices.push({ kind: "stillSaving" });
        return notices;
      }
      this.#tell(notices, item, value, error);
      this.#done(item, value, error, items.slice(at));
    }
    return notices;
  }

  /** Once the writes kept last time are all written (or kept again): what writing them found since opening, told once. */
  async keptWritten(): Promise<OpeningNotice[]> {
    await this.#until(() => !this.#items.some((item) => item.kept !== undefined));
    const found = this.#keptFound;
    this.#keptFound = [];
    return found;
  }

  /** A kept edit that wasn't written, told in `notices`. */
  #tell(notices: OpeningNotice[], item: Item, value: string | EditOutcome | null, error: unknown): void {
    const why = notApplied(value, error);
    if (item.kept !== undefined && item.kind === "edit" && why !== null) {
      notices.push({ kind: "editNotApplied", front: named(this.#frontOf(item.card)), why, keptIn: NOT_APPLIED_FILE });
    }
  }

  /** For tests, as quitting does: write everything now, waiting edits included. */
  async drain(): Promise<void> {
    this.#urgent = this.#seq;
    this.#draining = true;
    this.#changed();
    this.#run();
    await this.#until(() => this.#items.length === 0 || this.#failed !== null);
    this.#draining = false;
  }

  /** The stamp an edit goes from: a kept one's own, its batch told it; this session's, as `#stampFor` gives it. */
  #seenFor(item: Item & { kind: "edit" }): string {
    return item.kept !== undefined ? item.seen : this.#stampFor(item.card, item.editor, item.seen, item.edit);
  }

  /**
   * Sent before the page heard of this queue's own write, an edit goes from
   * the card's newest stamp: when every own write since `seen` was the same
   * editor's, or set none of its fields. Otherwise another editor changed
   * what it sets since it read the card, and it meets that change.
   */
  #stampFor(card: string, editor: string, seen: string, edit: CardEdit): string {
    const record = this.#cards.get(card);
    if (!record || record.current === null) {
      return seen;
    }
    const at = record.ours.map((write) => write.from).lastIndexOf(seen);
    const since = at < 0 ? null : record.ours.slice(at);
    return since?.every((write) => write.editor === editor || !overlaps(edit, write.fields)) ? record.current : seen;
  }

  #open(): void {
    if (this.#closed) {
      throw new CoreError({ kind: "failed", message: "the app is quitting" });
    }
  }

  #push(entry: Entry): void {
    this.#items.push({ ...entry, seq: this.#seq });
    this.#seq += 1;
    this.#changed();
    this.#run();
  }

  /** Where `editor`'s last queued edit of the card is, or -1. */
  #lastEdit(card: string, editor: string): number {
    for (let at = this.#items.length - 1; at >= 0; at -= 1) {
      const item = this.#items[at];
      if (item?.kind === "edit" && item.card === card && item.editor === editor) {
        return at;
      }
    }
    return -1;
  }

  #changed(): void {
    this.#wake?.();
    for (const listener of [...this.#listeners]) {
      listener();
    }
  }

  /** Resolves once `done` holds, or after `patience` ms. */
  #until(done: () => boolean, patience = Infinity): Promise<void> {
    if (done()) {
      return Promise.resolve();
    }
    return new Promise((resolve) => {
      const finish = () => {
        this.#listeners.delete(check);
        clearTimeout(timer);
        resolve();
      };
      const check = () => {
        if (done()) {
          finish();
        }
      };
      const timer = patience === Infinity ? undefined : setTimeout(finish, patience);
      this.#listeners.add(check);
    });
  }

  /** Whether the writer may write now: not once quitting, but while a drain writes. */
  #writing(): boolean {
    return this.#failed === null && (!this.#closed || this.#draining);
  }

  #run(): void {
    if (this.#running) {
      return;
    }
    this.#running = true;
    void this.#write().finally(() => {
      this.#running = false;
      // Queued after the writer last looked, before it stopped.
      if (this.#items.length > 0 && this.#writing()) {
        this.#run();
      }
    });
  }

  async #write(): Promise<void> {
    for (let head = this.#items[0]; head && this.#writing(); head = this.#items[0]) {
      if (head.kind === "edit" && head.seq >= this.#urgent) {
        const wait = head.readyAt - Date.now();
        if (wait > 0) {
          await new Promise<void>((resolve) => {
            const timer = setTimeout(resolve, wait);
            this.#wake = () => {
              clearTimeout(timer);
              resolve();
            };
          });
          this.#wake = null;
          continue;
        }
      }
      this.#inFlight = true;
      const delay = this.#writer.delay();
      if (delay > 0) {
        await sleep(delay);
      }
      // The item may have been replaced while the write was slow to start;
      // never dropped, as nothing is kept while a write is under way.
      const item = this.#items[0];
      if (item === undefined) {
        this.#inFlight = false;
        this.#changed();
        return;
      }
      let error: unknown = null;
      let value: string | EditOutcome | null = null;
      try {
        value = this.#writeOne(item);
      } catch (caught) {
        error = caught;
      }
      this.#inFlight = false;
      if (error !== null && waits(error)) {
        this.#failed = messageOf(error);
        this.#changed();
        return;
      }
      this.#tell(this.#keptFound, item, value, error);
      this.#done(item, value, error, this.#items);
      this.#items.shift();
      this.#changed();
    }
  }

  #writeOne(item: Item): string | EditOutcome | null {
    switch (item.kind) {
      case "review":
        return this.#writer.review(item.prompt, item.grade, item.mode, item.durationMs, item.at);
      case "retract": {
        const review = item.review ?? this.#reviews.get(item.ticket);
        if (review !== undefined) {
          this.#writer.retract(review);
        }
        return null;
      }
      case "edit":
        return this.#writer.edit(item.card, this.#seenFor(item), item.edit);
    }
  }

  /** Record what writing `item` did; `queued` is it and what follows it. */
  #done(item: Item, value: string | EditOutcome | null, error: unknown, queued: readonly Item[]): void {
    if (item.kind === "review") {
      if (error === null && typeof value === "string") {
        this.#reviews.set(item.ticket, value);
      } else if (item.kept === undefined) {
        // A kept answer's ticket is this queue's own: the page never had it.
        this.#gone.push(item.ticket);
      }
      return;
    }
    if (item.kind !== "edit") {
      return;
    }
    if (item.kept !== undefined) {
      // A kept edit tells only the edits its own session kept, as the core's
      // replay does: this session's records are its own.
      // A later edit from the same read goes on from it if it is the same
      // editor's or sets none of its fields; one of no editor known is its own.
      if (error === null && typeof value === "object" && value?.kind === "saved") {
        const from = item.seen;
        const changed = fieldsOf(item.edit);
        for (const later of queued) {
          const same = item.by !== undefined && later.kind === "edit" && later.by === item.by;
          if (later.kind === "edit" && later.kept === item.kept && later.card === item.card && later.seen === from && (same || !overlaps(later.edit, changed))) {
            later.seen = value.seen;
          }
        }
      }
      return;
    }
    // The stamp it was written from, found before this write is recorded.
    const from = this.#stampFor(item.card, item.editor, item.seen, item.edit);
    const record: CardRecord = this.#cards.get(item.card) ?? { settled: new Map(), ours: [], current: null };
    this.#cards.set(item.card, record);
    const remember = (settled: SettledEdit) => {
      record.settled.delete(item.editor);
      record.settled.set(item.editor, settled);
      const oldest = record.settled.keys().next();
      if (record.settled.size > EDITORS_KEPT && oldest.done !== true) {
        record.settled.delete(oldest.value);
      }
    };
    if (error !== null || value === null || typeof value === "string") {
      const refused = error instanceof CoreError ? error.detail : { kind: "failed" as const, message: messageOf(error) };
      remember({ edit: item.number, refused });
      record.ours = [];
      record.current = null;
      return;
    }
    remember({ edit: item.number, outcome: value });
    if (value.kind === "saved") {
      record.ours = [...record.ours.slice(-63), { from, editor: item.editor, fields: fieldsOf(item.edit) }];
      record.current = value.seen;
    } else if (value.kind !== "changedElsewhere" || value.card.seen !== record.current) {
      // Refused only for this queue's own writes, as another editor's edit
      // is, nothing else changed the card: its own writes still go on from
      // their stamp. Anything else forgets them.
      record.ours = [];
      record.current = null;
    }
  }
}
