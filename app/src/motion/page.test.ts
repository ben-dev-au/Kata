// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test, vi } from "vitest";
import { driftBeneath, returnFromBeneath, slideIn, slideOut } from "./page";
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

test("a page arriving holds its last frame until it is let go", () => {
  for (const arrive of [slideIn, returnFromBeneath]) {
    const animation = new Played();
    const cancel = vi.spyOn(animation, "cancel");
    const animate = vi.fn(() => animation);
    arrive({ animate } as unknown as HTMLElement);
    expect(animate).toHaveBeenCalledWith(expect.anything(), expect.objectContaining({ fill: "forwards" }));
    expect(cancel).not.toHaveBeenCalled();
    animation.finish();
    expect(cancel).toHaveBeenCalledOnce();
  }
});

test("a slide that starts late, or is paused, is never cut short", async () => {
  vi.useFakeTimers();
  try {
    const animation = new Played();
    const cancel = vi.spyOn(animation, "cancel");
    slideIn(element(animation));
    await vi.advanceTimersByTimeAsync(DURATION * 10);
    expect(cancel).not.toHaveBeenCalled();
  } finally {
    vi.useRealTimers();
  }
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
