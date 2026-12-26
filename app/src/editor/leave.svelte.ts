// SPDX-License-Identifier: AGPL-3.0-or-later
// Leaving a card being edited never drops what was typed. While a change
// made elsewhere waits for a choice, a save failed, the deck chosen was
// deleted elsewhere, or something typed can't be saved as it is, leaving is
// held and the editor says why; a phone that hides the app saves at once.
import type { Router } from "../nav/router.svelte";
import type { ImagesInFlight } from "./images";
import type { CardSaver, SaveState } from "./saver.svelte";

const NEXT_STEP: Partial<Record<SaveState, string>> = {
  changedElsewhere: "choose which version to keep first",
  failed: "try saving again first",
  gone: "add it as a new card first",
  deckGone: "choose another deck first",
};

/** Something typed that no save can take as it is. */
export interface Stray {
  /** What isn't saved and what to do about it; `null` with nothing stray. */
  why: () => string | null;
  /** The button that leaves without it. */
  leave: string;
  /** Take it out of what is typed. */
  drop: () => void;
}

/** Counts the leaves asked for one way: one still waiting gives way to the next, so two presses never leave two pages. */
interface Leaves {
  latest: number;
}

export class LeaveGuard {
  readonly #saver: CardSaver | null;
  readonly #images: ImagesInFlight | null;
  readonly #stray: Stray | null;
  #attached = false;
  /** Moves of the page stack, and Done in a review, which stands over the stack: neither calls off the other. */
  readonly #moves: Leaves = { latest: 0 };
  readonly #dones: Leaves = { latest: 0 };
  /** Leaving was refused; `retry` leaves anyway. */
  #asked = $state.raw<{ retry: () => void; among: Leaves } | null>(null);
  /** Left without saving, or added again as a new card: the card is written no more. */
  released = $state(false);

  constructor(saver: CardSaver | null, images: ImagesInFlight | null = null, stray: Stray | null = null) {
    this.#saver = saver;
    this.#images = images;
    this.#stray = stray;
  }

  /** Whether leaving now would lose what was typed. */
  get unsaved(): boolean {
    return this.#why !== null;
  }

  /** What isn't saved and what to do first, while leaving now would lose what was typed. */
  get #why(): string | null {
    if (!this.#saver || this.released) return null;
    const step = NEXT_STEP[this.#saver.state];
    if (step !== undefined) return `This edit isn't saved: ${step}.`;
    return this.#stray?.why() ?? null;
  }

  /** Whether only something stray holds a leave: the rest can be saved. */
  get #onlyStray(): boolean {
    return this.#saver !== null && !(this.#saver.state in NEXT_STEP) && this.#stray !== null;
  }

  /** What the button that leaves anyway says. */
  get leaveWords(): string {
    return this.#onlyStray && this.#stray ? this.#stray.leave : "Leave without saving";
  }

  /** What to do before leaving, while a leave is refused; null once it's resolved. */
  get held(): string | null {
    return this.#asked && this.#why;
  }

  /** Hold the page stack while work isn't saved, and save at once when the app is hidden; call what it returns to stop. */
  attach(router: Router): () => void {
    const hidden = () => {
      if (document.visibilityState === "hidden" && this.#saver && !this.released) {
        void this.#saver.flush();
      }
    };
    document.addEventListener("visibilitychange", hidden);
    this.#attached = true;
    const release = router.hold((retry) => this.#allow(retry, this.#moves, ++this.#moves.latest));
    // Once the save is no longer stuck (saved, or being tried again as you type or retry), the
    // refused leave is dropped for good: a later failure asks afresh, never replaying an old move.
    const settle = $effect.root(() => {
      $effect(() => {
        if (this.#asked && !this.unsaved) {
          this.#asked = null;
        }
      });
    });
    return () => {
      this.#attached = false;
      document.removeEventListener("visibilitychange", hidden);
      release();
      settle();
    };
  }

  /**
   * Save what's waiting; `true` once written, `false` (and the editor says
   * why) if it can't be yet, or when another leave was asked for meanwhile.
   */
  finish(retry: () => void): Promise<boolean> {
    return this.#finish(retry, this.#dones);
  }

  async #finish(retry: () => void, among: Leaves): Promise<boolean> {
    const asked = ++among.latest;
    // An image still being kept goes in first, so it's saved with the rest.
    await this.#images?.settled();
    await this.#saver?.flush();
    return asked === among.latest && this.#allow(retry, among, asked);
  }

  /**
   * Leave without saving: nothing more is written, and what the core still
   * holds is dropped. Where only something stray holds the leave, that
   * alone is dropped, and the rest is saved first, an image on its way too.
   */
  leaveAnyway(): void {
    const { retry, among } = this.#asked ?? { retry: undefined, among: this.#moves };
    this.#asked = null;
    if (this.#onlyStray) {
      this.#stray?.drop();
      if (retry) this.#leaveOnceSaved(retry, among);
      return;
    }
    // Any leave still waiting has nothing left to wait for, and closes nothing opened since.
    this.#moves.latest += 1;
    this.#dones.latest += 1;
    void this.#saver?.discard();
    this.release();
    retry?.();
  }

  /** Save what's waiting, then leave, unless the save asks something first or another leave took its place. */
  #leaveOnceSaved(retry: () => void, among: Leaves): void {
    void this.#finish(retry, among).then((saved) => {
      if (saved && this.#attached) retry();
    });
  }

  /** Stop writing this card (left, or added again as a new one). */
  release(): void {
    this.released = true;
    this.#saver?.dispose();
  }

  /** Whether the leave numbered `asked` among its kind can go now; if not, it is kept to go later or to be asked about. */
  #allow(retry: () => void, among: Leaves, asked: number): boolean {
    if (this.#images?.busy && !this.released) {
      // An image is still being kept: leave once it has gone in (a moment) and is saved, not before.
      // One of its kind already asked about gives way to it.
      if (this.#asked?.among === among) {
        this.#asked = null;
      }
      void this.#images.settled().then(() => {
        if (this.#attached && asked === among.latest) {
          this.#leaveOnceSaved(retry, among);
        }
      });
      return false;
    }
    if (!this.unsaved) {
      return true;
    }
    this.#asked = { retry, among };
    return false;
  }
}
