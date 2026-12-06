// SPDX-License-Identifier: AGPL-3.0-or-later
// Review opens as a full page over everything, out of the button pressed.
import { tick } from "svelte";

export class ReviewLayer {
  #from = $state.raw<HTMLElement | null>(null);

  /** The button review grew out of, while it is open. */
  get from(): HTMLElement | null {
    return this.#from;
  }

  get isOpen(): boolean {
    return this.#from !== null;
  }

  open(from: HTMLElement): void {
    this.#from = from;
  }

  /** Called once review has shrunk away: focus goes back to its button. */
  closed(): void {
    const from = this.#from;
    this.#from = null;
    void tick().then(() => from?.focus());
  }
}
