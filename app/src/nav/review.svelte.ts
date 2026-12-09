// SPDX-License-Identifier: AGPL-3.0-or-later
// Review opens as a full page over everything, out of the button pressed.
import { tick } from "svelte";
import type { Ask, Scope, StudyMode } from "../core/api";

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
  }

  /** Called once review has shrunk away: focus goes back to its button. */
  closed(): void {
    const from = this.#from;
    this.#from = null;
    void tick().then(() => from?.focus());
  }
}
