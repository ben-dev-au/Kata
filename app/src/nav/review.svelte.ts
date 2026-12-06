// SPDX-License-Identifier: AGPL-3.0-or-later
// Review opens as a full page over everything, out of the button pressed.
import { tick } from "svelte";

export class ReviewLayer {
  #from = $state.raw<HTMLElement | null>(null);
  #mode = $state("Review");
  #what = $state("");

  /** The button review grew out of, while it is open. */
  get from(): HTMLElement | null {
    return this.#from;
  }

  get isOpen(): boolean {
    return this.#from !== null;
  }

  /** The study mode, as its heading names it. */
  get mode(): string {
    return this.#mode;
  }

  /** What is studied: a deck's name, or every deck. */
  get what(): string {
    return this.#what;
  }

  open(from: HTMLElement, mode = "Review", what = "Every deck"): void {
    this.#mode = mode;
    this.#what = what;
    this.#from = from;
  }

  /** Called once review has shrunk away: focus goes back to its button. */
  closed(): void {
    const from = this.#from;
    this.#from = null;
    void tick().then(() => from?.focus());
  }
}
