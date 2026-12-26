// SPDX-License-Identifier: AGPL-3.0-or-later
// The made-up picture the picture card tests use, and pointer moves on it.
import { readFileSync } from "node:fs";
import { expect, type Locator, type Page } from "@playwright/test";

export const CELL = readFileSync(new URL("pictures/cell.svg", import.meta.url));

/** Every card picture the page asks for is the plant cell. */
export async function serveCell(page: Page): Promise<void> {
  await page.route("http://kata-media.localhost/**", (route) => route.fulfill({ status: 200, contentType: "image/svg+xml", body: CELL }));
}

export async function still(page: Page): Promise<void> {
  await expect.poll(() => page.evaluate(() => document.getAnimations().filter((a) => a.playState === "running").length)).toBe(0);
}

/** Where `inner` sits in `outer`, as percentages of it: left, top, width, height. */
export async function within(inner: Locator, outer: Locator): Promise<number[]> {
  const [a, b] = [await inner.boundingBox(), await outer.boundingBox()];
  if (!a || !b) throw new Error("not on the page");
  return [((a.x - b.x) / b.width) * 100, ((a.y - b.y) / b.height) * 100, (a.width / b.width) * 100, (a.height / b.height) * 100];
}

export function near(is: number[], should: number[], by = 0.6): void {
  should.forEach((s, i) => expect(Math.abs((is[i] ?? NaN) - s), `${is.join(" ")} against ${should.join(" ")}`).toBeLessThan(by));
}

/** Two fingers on `picture`, from one distance apart to another, moved sideways too; `first` drags one finger alone before. */
export async function pinch(picture: Locator, from: number, to: number, aside = 0, first = 0): Promise<void> {
  await picture.evaluate(
    (el, { from, to, aside, first }) => {
      const at = el.getBoundingClientRect();
      const [x, y] = [at.left + at.width / 2, at.top + at.height / 2];
      const send = (type: string, id: number, dx: number) =>
        el.dispatchEvent(new PointerEvent(type, { pointerId: id, pointerType: "touch", isPrimary: id === 11, clientX: x + dx, clientY: y, bubbles: true, cancelable: true, buttons: 1 }));
      send("pointerdown", 11, -from / 2 - first);
      if (first > 0) send("pointermove", 11, -from / 2);
      send("pointerdown", 12, from / 2);
      for (let i = 1; i <= 5; i += 1) {
        const apart = from + ((to - from) * i) / 5;
        const by = (aside * i) / 5;
        send("pointermove", 11, by - apart / 2);
        send("pointermove", 12, by + apart / 2);
      }
      send("pointerup", 11, aside - to / 2);
      send("pointerup", 12, aside + to / 2);
    },
    { from, to, aside, first },
  );
}
