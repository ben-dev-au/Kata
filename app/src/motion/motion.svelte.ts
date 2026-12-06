// SPDX-License-Identifier: AGPL-3.0-or-later
// Whether things move: not when the system asks for reduced motion, nor
// when Kata's own setting does.
import { MediaQuery } from "svelte/reactivity";
import { readSetting, writeSetting } from "../settings/stored";

const KEY = "kata.reduce-motion";

export class Motion {
  readonly #system = new MediaQuery("prefers-reduced-motion: reduce");
  #own = $state(readSetting(KEY) === "on");

  /** Kata's own setting, whatever the system's. */
  get own(): boolean {
    return this.#own;
  }

  set own(on: boolean) {
    this.#own = on;
    writeSetting(KEY, on ? "on" : null);
  }

  get reduced(): boolean {
    return this.#system.current || this.#own;
  }
}

/** Finish every running animation at once, so nothing is left half-way. */
export function settleAll(root: Document = document): void {
  for (const animation of root.getAnimations()) {
    animation.finish();
  }
}
