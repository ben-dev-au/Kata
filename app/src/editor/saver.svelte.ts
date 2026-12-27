// SPDX-License-Identifier: AGPL-3.0-or-later
// Saving a card that's open to edit: each change goes to the core's write
// queue at once, which writes it half a second after typing stops, or at
// once when asked (on leaving), and before the app quits. Each save goes
// from the stamp of the last read or save, so a change made elsewhere
// meanwhile is never overwritten: the saver stops, holds their card, and
// waits to be told which to keep.
import { CoreError, isGone, type CardEdit, type CoreApi, type EditableCard, type SettledEdit } from "../core/api";
import { changesFrom, draftOf, inputOf, type Draft } from "./draft";

/** What adding to, or moving a card into, a deck deleted elsewhere says. */
export const DECK_GONE = "That deck has been deleted, perhaps on another device. Choose another deck.";

/**
 * How long a saver whose edits wait behind a failed write waits before
 * asking after them again: another window may let the queue go on.
 */
export const RECHECK_MS = 2_000;

/** This page load's own mark, so a label never meets an earlier load's edits still queued. */
const LOAD = Array.from(crypto.getRandomValues(new Uint32Array(2)), (n) => n.toString(36)).join("");
let editors = 0;

/** A label of its own for each editor, so the core keeps its edits apart from another's. */
function newEditorLabel(): string {
  editors += 1;
  return `${LOAD}-${String(editors)}`;
}

/** The core's queue waits for a retry: what it holds is kept, to be written once it goes on. */
function stalled(error: unknown): boolean {
  return error instanceof CoreError && error.detail.kind === "failed";
}

/**
 * `waiting`: a change is queued to save; `saving`: being written now, on
 * leaving; `changedElsewhere` and `gone` stop saving until resolved;
 * `failed` tries again on the next change; `deckGone`: the deck it was
 * moving to was deleted, and saving waits for another deck to be chosen.
 */
export type SaveState = "saved" | "waiting" | "saving" | "changedElsewhere" | "gone" | "deckGone" | "failed";

interface Sent {
  draft: Draft;
  deck: string;
}

export class CardSaver {
  state = $state<SaveState>("saved");
  /** The card as changed elsewhere, while that waits to be resolved. */
  theirs = $state.raw<EditableCard | null>(null);
  readonly #core: CoreApi;
  readonly #id: string;
  /** This editor's own label: the core merges, tells and drops only its own edits. */
  readonly #editor = newEditorLabel();
  #seen: string;
  #saved: Draft;
  #savedDeck: string;
  #draft: Draft;
  #deck: string;
  /** The deck found deleted, while `deckGone`. */
  #goneDeck: string | null = null;
  /** What each edit queued and not yet known written held, by the number queueing gave it. Bookkeeping only, never shown. */
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- never shown
  readonly #sent = new Map<number, Sent>();
  /** The last edit handed to the core. */
  #lastSent: Sent | null = null;
  /**
   * Fields the edits since the last known save set: each later edit sets
   * them all, so a change taken back before it is known written is taken
   * back on disk too. Bookkeeping only, never shown.
   */
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- never shown
  readonly #touched = new Set<keyof CardEdit>();
  /** Calls to the core, one after another, so they arrive in order. */
  #chain: Promise<void> = Promise.resolve();
  #queuing = 0;
  /** Asking the core what became of the edits queued. */
  #settling: Promise<void> | null = null;
  /** The last edit whose outcome has been taken in. */
  #handled = -1;
  /** Left without saving: nothing more is sent. */
  #discarded = false;
  /** Nobody shows the state any more: a stalled queue is not asked after again. */
  #disposed = false;
  /** Ends the watch's pause behind a stalled queue early, for an edit just sent. */
  #wake: (() => void) | null = null;

  readonly #ondeckgone: () => void;

  /** `ondeckgone`: the deck it was moving to was deleted; read the decks again. */
  constructor(core: CoreApi, card: EditableCard, ondeckgone: () => void = () => undefined) {
    this.#core = core;
    this.#ondeckgone = ondeckgone;
    this.#id = card.id;
    this.#seen = card.seen;
    this.#saved = draftOf(card);
    this.#draft = this.#saved;
    this.#savedDeck = card.deck;
    this.#deck = card.deck;
  }

  /** The deck the card is in, or is moving to. */
  get deck(): string {
    return this.#deck;
  }

  get #stopped(): boolean {
    return this.#discarded || this.state === "changedElsewhere" || this.state === "gone";
  }

  /** Still aimed at the deck found deleted: nothing is sent until another is chosen. */
  get #atGoneDeck(): boolean {
    return this.state === "deckGone" && this.#deck === this.#goneDeck;
  }

  /** The card now reads `draft`, in `deck`: queue it, to save after a pause. */
  change(draft: Draft, deck: string): void {
    this.#draft = draft;
    this.#deck = deck;
    if (this.#stopped || this.#atGoneDeck) {
      return;
    }
    const edit = this.#edit();
    if (edit === null) {
      if (this.state === "waiting" || this.state === "failed" || this.state === "deckGone") {
        this.state = "saved";
      }
      return;
    }
    this.#send(edit);
  }

  /** Save now whatever is waiting; resolves once it is written (or refused). */
  async flush(): Promise<void> {
    const edit = this.#stopped || this.#atGoneDeck ? null : this.#edit();
    // After a failed save, sent again even unchanged: that is "Try again".
    const unsent = this.#lastSent?.draft !== this.#draft || this.#lastSent.deck !== this.#deck;
    if (edit !== null && (unsent || this.state === "failed")) {
      this.#send(edit);
    }
    await this.#chain;
    if (this.#sent.size === 0) {
      return;
    }
    this.state = "saving";
    try {
      this.#took(await this.#core.flushEdit(this.#id, this.#editor));
    } catch (error) {
      this.#refused(error);
    }
  }

  /** The card as last saved here: what this window's changes were made to. */
  get opened(): Readonly<Draft> {
    return this.#saved;
  }

  /** Save this window's card over the one changed elsewhere. */
  keepMine(): Promise<void> {
    const theirs = this.theirs;
    if (theirs === null) {
      return this.flush();
    }
    this.#from(theirs);
    return this.flush();
  }

  /** Drop this window's changes for the card as changed elsewhere; what to show now. */
  useTheirs(): Draft {
    const theirs = this.theirs;
    if (theirs !== null) {
      this.#from(theirs);
      this.#draft = this.#saved;
      this.#deck = this.#savedDeck;
    }
    return this.#draft;
  }

  /** What was queued is written by the core, even after the window goes; a stalled queue is no longer asked after. */
  dispose(): void {
    this.#disposed = true;
    this.#wake?.();
  }

  /** Leave without saving: the core drops this editor's edits still queued, and nothing more is sent. */
  discard(): Promise<void> {
    this.#discarded = true;
    this.#wake?.();
    this.#chain = this.#chain.then(() => this.#core.discardEdit(this.#id, this.#editor)).catch(() => undefined);
    return this.#chain;
  }

  #from(card: EditableCard): void {
    this.#seen = card.seen;
    this.#saved = draftOf(card);
    this.#savedDeck = card.deck;
    this.#sent.clear();
    this.#touched.clear();
    this.#lastSent = null;
    this.theirs = null;
    this.state = "saved";
  }

  /** What to send: what changed since the last known save, and every field an edit since has set. */
  #edit(): CardEdit | null {
    const edit = changesFrom(this.#saved, this.#draft);
    if (this.#deck !== this.#savedDeck || this.#touched.has("deck")) {
      edit.deck = this.#deck;
    }
    const now: Required<Omit<CardEdit, "deck">> = { ...inputOf(this.#draft), nice: this.#draft.nice };
    for (const field of this.#touched) {
      if (field !== "deck" && !(field in edit)) {
        Object.assign(edit, { [field]: now[field] });
      }
    }
    return Object.keys(edit).length === 0 ? null : edit;
  }

  #send(edit: CardEdit): void {
    const retry = this.state === "failed";
    this.state = "waiting";
    const sent: Sent = { draft: this.#draft, deck: this.#deck };
    this.#lastSent = sent;
    for (const field of Object.keys(edit) as (keyof CardEdit)[]) {
      this.#touched.add(field);
    }
    this.#queuing += 1;
    this.#chain = this.#chain.then(async () => {
      try {
        if (retry) {
          await this.#core.retryWrites();
        }
        const number = await this.#core.editCardLater(this.#id, this.#editor, this.#seen, edit);
        this.#sent.set(number, sent);
      } catch {
        this.state = "failed";
      } finally {
        this.#queuing -= 1;
      }
    });
    this.#wake?.();
    this.#watch();
  }

  /** Ask what became of the edits queued, until each is known. */
  #watch(): void {
    if (this.#settling) {
      return;
    }
    /** Left behind a stalled queue with nobody to show it: not watched afresh. */
    let parked = false;
    this.#settling = (async () => {
      for (;;) {
        await this.#chain;
        if (this.#sent.size === 0 || this.#stopped) {
          return;
        }
        const asked = Math.max(...this.#sent.keys());
        try {
          this.#took(await this.#core.settleEdit(this.#id, this.#editor));
        } catch (error) {
          this.#refused(error);
          if (!stalled(error)) {
            return;
          }
          // Still queued behind a failed write: ask again in a while, while shown.
          if (!this.#disposed) {
            await this.#pause();
          }
          if (this.#disposed) {
            parked = true;
            return;
          }
          continue;
        }
        this.#dropped(asked);
      }
    })().finally(() => {
      this.#settling = null;
      // An edit queued as this watch ended is watched afresh.
      if ((this.#sent.size > 0 || this.#queuing > 0) && !this.#stopped && !parked) {
        this.#watch();
      }
    });
  }

  /** Wait `RECHECK_MS`, or less if an edit is sent, or the saver is left or disposed, meanwhile. */
  #pause(): Promise<void> {
    return new Promise<void>((resolve) => {
      const timer = setTimeout(resolve, RECHECK_MS);
      this.#wake = () => {
        clearTimeout(timer);
        resolve();
      };
    }).finally(() => {
      this.#wake = null;
    });
  }

  /** Take in what became of this editor's last edit of the card written. */
  #took(settled: SettledEdit | null): void {
    if (settled === null || settled.edit <= this.#handled) {
      return;
    }
    if ("refused" in settled) {
      this.#refused(new CoreError(settled.refused));
      return;
    }
    this.#handled = settled.edit;
    const sent = this.#sent.get(settled.edit);
    for (const number of [...this.#sent.keys()]) {
      if (number <= settled.edit) {
        this.#sent.delete(number);
      }
    }
    const { outcome } = settled;
    if (outcome.kind === "changedElsewhere") {
      this.#sent.clear();
      this.theirs = outcome.card;
      this.state = "changedElsewhere";
      return;
    }
    if (outcome.kind === "gone") {
      this.#sent.clear();
      this.state = "gone";
      return;
    }
    this.#seen = outcome.seen;
    if (sent) {
      this.#saved = sent.draft;
      this.#savedDeck = sent.deck;
    }
    if (this.#sent.size > 0 || this.#queuing > 0) {
      this.state = "waiting";
      return;
    }
    this.#touched.clear();
    const edit = this.#edit();
    if (edit === null) {
      this.state = "saved";
    } else {
      this.#send(edit);
    }
  }

  /**
   * The core answers once none of this editor's edits of the card is
   * queued, so an edit up to `asked` not taken in was never written (the
   * core no longer holds it). Send what it held again, rather than ask
   * after it for ever.
   */
  #dropped(asked: number): void {
    const unheard = [...this.#sent.keys()].filter((number) => number <= asked);
    if (unheard.length === 0 || this.#stopped) {
      return;
    }
    for (const number of unheard) {
      this.#sent.delete(number);
    }
    if (this.#sent.size > 0 || this.#queuing > 0) {
      return;
    }
    const edit = this.#edit();
    if (edit === null) {
      this.state = "saved";
    } else {
      this.#send(edit);
    }
  }

  /**
   * An edit the core refused: a deck deleted since it was shown, or a fault.
   * A queue stalled on a failed write still holds the edits: they stay
   * watched, as they are written once it goes on.
   */
  #refused(error: unknown): void {
    if (this.#sent.size === 0 && this.#queuing === 0) {
      // Already taken in.
      return;
    }
    if (stalled(error)) {
      this.state = "failed";
      this.#watch();
      return;
    }
    const numbers = [...this.#sent.keys()];
    const last = numbers.length > 0 ? this.#sent.get(Math.max(...numbers)) : undefined;
    this.#handled = Math.max(this.#handled, ...numbers);
    this.#sent.clear();
    if (!isGone(error)) {
      this.state = "failed";
      return;
    }
    const deck = last?.deck ?? this.#deck;
    this.#goneDeck = deck;
    if (this.#deck === deck) {
      // Typing meanwhile still names that deck: it waits for another.
      this.state = "deckGone";
    } else {
      const edit = this.#edit();
      if (edit === null) {
        // Another deck was chosen meanwhile, and nothing is left to save.
        this.state = "saved";
      } else {
        this.#send(edit);
      }
    }
    this.#ondeckgone();
  }
}
