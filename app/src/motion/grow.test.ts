// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test, vi } from "vitest";
import { boxTransform, shrinkInto } from "./grow";
import { DURATION } from "./spring";

test("the transform draws the full box over the button", () => {
  const button = { left: 20, top: 600, width: 120, height: 48 };
  const screen = { left: 0, top: 0, width: 400, height: 800 };
  expect(boxTransform(button, screen)).toBe("translate(20px, 600px) scale(0.3, 0.06)");
  expect(boxTransform(screen, screen)).toBe("translate(0px, 0px) scale(1, 1)");
  expect(boxTransform(button, { left: 0, top: 0, width: 0, height: 0 })).toBe("translate(20px, 600px) scale(120, 48)");
});

/** An element whose animations never say they finished or were cancelled, as a busy WebKit can leave one. */
function stuck(): HTMLElement {
  const animation = new EventTarget();
  return {
    animate: () => animation,
    getBoundingClientRect: () => ({ left: 0, top: 0, width: 400, height: 800 }),
  } as unknown as HTMLElement;
}

test("a_shrink_whose_animation_never_ends_still_resolves", async () => {
  vi.useFakeTimers();
  try {
    let done = false;
    void shrinkInto(stuck(), stuck(), null).then(() => (done = true));
    await vi.advanceTimersByTimeAsync(DURATION - 1);
    expect(done).toBe(false);
    await vi.advanceTimersByTimeAsync(200);
    expect(done).toBe(true);
  } finally {
    vi.useRealTimers();
  }
});
