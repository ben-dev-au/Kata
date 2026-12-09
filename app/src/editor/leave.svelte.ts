// SPDX-License-Identifier: AGPL-3.0-or-later
// Leaving a card being edited never drops what was typed. While a change
// made elsewhere waits for a choice, a save failed, or the deck chosen was
// deleted elsewhere, leaving is held and the editor says why; a phone that
// hides the app saves at once.
import type { Router } from "../nav/router.svelte";
import type { ImagesInFlight } from "./images";
import type { CardSaver, SaveState } from "./saver.svelte";

const NEXT_STEP: Partial<Record<SaveState, string>> = {
  changedElsewhere: "choose which version to keep first",
  failed: "try saving again first",
  gone: "add it as a new card first",
  deckGone: "choose another deck first",
};

export class LeaveGuard {
  readonly #saver: CardSaver | null;
  readonly #images: ImagesInFlight | null;
  #attached = false;
  /** Leaving was refused; `retry` leaves anyway. */
  #asked = $state.raw<{ retry: () => void } | null>(null);
  /** Left without saving, or added again as a new card: the card is written no more. */
  released = $state(false);

  constructor(saver: CardSaver | null, images: ImagesInFlight | null = null) {
    this.#saver = saver;
    this.#images = images;
  }

  /** Whether leaving now would lose what was typed. */
  get unsaved(): boolean {
    const state = this.#saver?.state;
    return !this.released && state !== undefined && state in NEXT_STEP;
  }

  /** What to do before leaving, while a leave is refused; null once it's resolved. */
  get held(): string | null {
    const step = this.#saver ? NEXT_STEP[this.#saver.state] : undefined;
    return this.#asked && step && !this.released ? `This edit isn't saved: ${step}.` : null;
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
    const release = router.hold((retry) => this.#allow(retry));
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

  /** Save what's waiting; `true` once written, `false` (and the editor says why) if it can't be yet. */
  async finish(retry: () => void): Promise<boolean> {
    // An image still being kept goes in first, so it's saved with the rest.
    await this.#images?.settled();
    await this.#saver?.flush();
    return this.#allow(retry);
  }

  /** Leave without saving: nothing more is written, and what the core still holds is dropped. */
  leaveAnyway(): void {
    const retry = this.#asked?.retry;
    this.#asked = null;
    void this.#saver?.discard();
    this.release();
    retry?.();
  }

  /** Stop writing this card (left, or added again as a new one). */
  release(): void {
    this.released = true;
    this.#saver?.dispose();
  }

  #allow(retry: () => void): boolean {
    if (this.#images?.busy && !this.released) {
      // An image is still being kept: leave once it has gone in (a moment), not before.
      void this.#images.settled().then(() => {
        if (this.#attached) {
          retry();
        }
      });
      return false;
    }
    if (!this.unsaved) {
      return true;
    }
    this.#asked = { retry };
    return false;
  }
}
