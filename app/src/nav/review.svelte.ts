// SPDX-License-Identifier: AGPL-3.0-or-later
// Review opens as a full page over everything, out of the button pressed.
import { tick } from "svelte";
import type { Ask, Scope, StudyMode } from "../core/api";
import { drawnAgain, placeOf } from "./router.svelte";

/** Each mode as review's heading names it. */
export const MODE_TITLES: Readonly<Record<StudyMode, string>> = {
  flip: "Review",
  typed: "Typed answer",
  multiple_choice: "Multiple choice",
  match: "Match",
  cram: "Cram",
};

export class ReviewLayer {
  #from = $state.raw<HTMLElement | null>(null);
  /** Where that button was drawn, to find it again if it is drawn afresh meanwhile. */
  #fromAt: readonly number[] | null = null;
  #mode = $state<StudyMode>("flip");
  #scope = $state.raw<Scope>({ kind: "all" });
  #ask = $state<Ask>("today");

  /** The button review grew out of, while it is open. */
  get from(): HTMLElement | null {
    return this.#from;
  }

  get isOpen(): boolean {
    return this.#from !== null;
  }

  get mode(): StudyMode {
    return this.#mode;
  }

  /** The mode, as its heading names it. */
  get title(): string {
    return MODE_TITLES[this.#mode];
  }

  /** What is studied: every deck, or one. */
  get scope(): Scope {
    return this.#scope;
  }

  /** What Flip asks. */
  get ask(): Ask {
    return this.#ask;
  }

  open(from: HTMLElement, mode: StudyMode = "flip", scope: Scope = { kind: "all" }, ask: Ask = "today"): void {
    this.#mode = mode;
    this.#scope = scope;
    this.#ask = ask;
    this.#from = from;
    this.#fromAt = placeOf(from);
  }

  /**
   * Called once review has shrunk away: focus goes back to its button, or
   * to the button drawn in its place meanwhile, or else to the page's
   * title, as going back gives it.
   */
  closed(): void {
    const [from, at] = [this.#from, this.#fromAt];
    this.#from = null;
    void tick().then(() => {
      const to = drawnAgain(from, at);
      (to?.isConnected ? to : document.querySelector<HTMLElement>("[data-top] h1"))?.focus();
    });
  }
}
