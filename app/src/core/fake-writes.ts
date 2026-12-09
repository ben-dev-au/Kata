// SPDX-License-Identifier: AGPL-3.0-or-later
// The made-up core's write queue, as the real one in Rust: answers, undos
// and card edits are queued at once and written in order behind the page,
// an edit half a second after its last change. A fault that will always
// fail drops the item; a disk fault stops the queue until it is retried.
import { CoreError, EDIT_DELAY_MS, type CardEdit, type EditOutcome, type Grade, type PromptRef, type SettledEdit, type StudyMode, type WriteState } from "./api";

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
  | { kind: "retract"; ticket: string }
  | { kind: "edit"; card: string; editor: string; number: number; seen: string; edit: CardEdit; readyAt: number };

type Item = Entry & { seq: number };

interface CardRecord {
  /** Each editor's last edit written and what came of it, the editor heard from last at the end. */
  settled: Map<string, SettledEdit>;
  /** Stamps this queue's own writes replaced, and the stamp the last gave. */
  ours: string[];
  current: string | null;
}

const SETTLE_PATIENCE_MS = 5_000;

/** Editors of one card whose last result is remembered: far more than can be open on it at once. */
const EDITORS_KEPT = 64;

/** A disk or busy fault: the item waits for a retry. */
function kept(error: unknown): error is CoreError {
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
  /** Wakes the writer from waiting on an edit's half second. */
  #wake: (() => void) | null = null;

  constructor(writer: Writer) {
    this.#writer = writer;
  }

  /** Nothing is queued. */
  get empty(): boolean {
    return this.#items.length === 0;
  }

  review(prompt: PromptRef, grade: Grade, mode: StudyMode, durationMs: number): string {
    const ticket = String(this.#tickets);
    this.#tickets += 1;
    // Held as given now, as the core holds its own copy: the caller may reuse its object.
    this.#push({ kind: "review", ticket, prompt: { card: prompt.card, key: prompt.key }, grade, mode, durationMs, at: Date.now() });
    return ticket;
  }

  retract(ticket: string): void {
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

  retry(): void {
    this.#failed = null;
    this.#changed();
    this.#run();
  }

  /**
   * Once everything queued before now is written (waiting edits at once),
   * or a write has failed: `null`, or the fault it stopped at. `retry`
   * tries a failed head again first, as a direct write does.
   */
  async caughtUp(retry = false): Promise<string | null> {
    const target = this.#seq;
    const reached = () => (this.#items[0]?.seq ?? Infinity) >= target;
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

  /** For tests, as quitting does: write everything now, waiting edits included. */
  drain(): Promise<void> {
    this.#urgent = this.#seq;
    this.#changed();
    return this.#until(() => this.#items.length === 0 || this.#failed !== null);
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

  #run(): void {
    if (this.#running) {
      return;
    }
    this.#running = true;
    void this.#write().finally(() => {
      this.#running = false;
      // Queued after the writer last looked, before it stopped.
      if (this.#items.length > 0 && this.#failed === null) {
        this.#run();
      }
    });
  }

  async #write(): Promise<void> {
    for (let head = this.#items[0]; head && this.#failed === null; head = this.#items[0]) {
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
      // The item may have been replaced while the write was slow to start.
      const item = this.#items[0] ?? head;
      let error: unknown = null;
      let value: string | EditOutcome | null = null;
      try {
        value = this.#writeOne(item);
      } catch (caught) {
        error = caught;
      }
      this.#inFlight = false;
      if (error !== null && kept(error)) {
        this.#failed = messageOf(error);
        this.#changed();
        return;
      }
      this.#done(item, value, error);
      this.#items.shift();
      this.#changed();
    }
  }

  #writeOne(item: Item): string | EditOutcome | null {
    switch (item.kind) {
      case "review":
        return this.#writer.review(item.prompt, item.grade, item.mode, item.durationMs, item.at);
      case "retract": {
        const review = this.#reviews.get(item.ticket);
        if (review !== undefined) {
          this.#writer.retract(review);
        }
        return null;
      }
      case "edit": {
        const record = this.#cards.get(item.card);
        // Sent before the page heard of this queue's own write: it goes from that write.
        const seen = record?.ours.includes(item.seen) && record.current !== null ? record.current : item.seen;
        return this.#writer.edit(item.card, seen, item.edit);
      }
    }
  }

  #done(item: Item, value: string | EditOutcome | null, error: unknown): void {
    if (item.kind === "review") {
      if (error === null && typeof value === "string") {
        this.#reviews.set(item.ticket, value);
      } else {
        this.#gone.push(item.ticket);
      }
      return;
    }
    if (item.kind !== "edit") {
      return;
    }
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
      const from = record.ours.includes(item.seen) && record.current !== null ? record.current : item.seen;
      record.ours = [...record.ours.slice(-63), from];
      record.current = value.seen;
    } else {
      record.ours = [];
      record.current = null;
    }
  }
}
