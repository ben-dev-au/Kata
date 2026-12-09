// SPDX-License-Identifier: AGPL-3.0-or-later
// Quitting while writes still wait (decision 99): the core holds the quit
// when a write fails, and the dialog offers Try again or Quit anyway, which
// keeps what is left to save the next time Kata opens.
import type { CoreApi, Unsaved } from "../core/api";

/** "Still saving 3 answers": by kind when there is one kind, as changes when there are more. */
export function stillSaving(left: Unsaved): string {
  const total = left.answers + left.edits + left.undos;
  const noun = left.answers === total ? "answer" : left.edits === total ? "card edit" : "change";
  return `Still saving ${String(total)} ${noun}${total === 1 ? "" : "s"}`;
}

/** Said after trying again while saving still fails. */
export const NOT_YET = "Not saved yet.";

/** Said when quitting anyway couldn't keep what was left. */
export const NOT_KEPT = "Kata couldn't keep them to save later, so it's still open. Try again.";

export class QuitGuard {
  /** What is left while the quit is held; `null` while it isn't. */
  held = $state.raw<Unsaved | null>(null);
  /** Trying again, or keeping what is left: the other answer waits. */
  busy = $state(false);
  /** Why the last answer didn't let the app go, in words for the dialog. */
  problem = $state<string | null>(null);
  readonly #core: CoreApi;

  constructor(core: CoreApi) {
    this.#core = core;
  }

  /** Wait for the core to hold a quit; call what it returns to stop. */
  watch(): () => void {
    let stopped = false;
    this.#core
      .quitHeld()
      .then((left) => {
        if (!stopped) {
          this.held = left;
        }
      })
      .catch(() => undefined);
    return () => {
      stopped = true;
    };
  }

  /** Try what is left again; the app goes once it is all saved. */
  async tryAgain(): Promise<void> {
    if (this.busy || this.held === null) {
      return;
    }
    this.busy = true;
    this.problem = null;
    try {
      const left = await this.#core.retryQuit();
      this.held = left;
      this.problem = left === null ? null : NOT_YET;
    } catch {
      this.problem = NOT_YET;
    } finally {
      this.busy = false;
    }
  }

  /** Keep what is left to save the next time Kata opens, and go. */
  async quitAnyway(): Promise<void> {
    if (this.busy || this.held === null) {
      return;
    }
    this.busy = true;
    this.problem = null;
    try {
      await this.#core.quitAnyway();
      this.held = null;
    } catch {
      this.problem = NOT_KEPT;
    } finally {
      this.busy = false;
    }
  }
}
