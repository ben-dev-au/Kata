// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test, vi } from "vitest";
import { driftBeneath, slideOut } from "./page";
import { DURATION } from "./spring";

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

test("a_page_whose_slide_never_ends_is_still_gone_once", async () => {
  vi.useFakeTimers();
  try {
    const animation = new EventTarget();
    const page = { animate: () => animation } as unknown as HTMLElement;
    let gone = 0;
    slideOut(page, () => (gone += 1));
    await vi.advanceTimersByTimeAsync(DURATION + 200);
    expect(gone).toBe(1);
    // The event arriving late runs nothing more.
    animation.dispatchEvent(new Event("finish"));
    expect(gone).toBe(1);
  } finally {
    vi.useRealTimers();
  }
});
