// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { driftBeneath } from "./page";

/** An animation as browsers run one: cancelling it once it has finished
 * still fires its cancel event (Chromium and WebKit both do). */
class Played extends EventTarget {
  #idle = false;
  finish(): void {
    this.dispatchEvent(new Event("finish"));
  }
  cancel(): void {
    if (!this.#idle) {
      this.#idle = true;
      this.dispatchEvent(new Event("cancel"));
    }
  }
}

function element(animation: Played): HTMLElement {
  return { animate: () => animation } as unknown as HTMLElement;
}

test("the page beneath is done once when its drift finishes", () => {
  const animation = new Played();
  let done = 0;
  driftBeneath(element(animation), () => (done += 1));
  animation.finish();
  expect(done).toBe(1);
});

test("the page beneath is done once when its drift is stopped", () => {
  const animation = new Played();
  let done = 0;
  driftBeneath(element(animation), () => (done += 1));
  animation.cancel();
  expect(done).toBe(1);
});
