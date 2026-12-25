// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { TOPIC_MIN_REM, roomForSidebar, roomForTopics } from "./wide";

test("the list stands beside a page only once both have room, at any text size", () => {
  for (const rem of [16, 20, 24]) {
    const least = Array.from({ length: 3000 }, (_, width) => width).find((width) => roomForTopics(width, rem)) ?? 0;
    // What is left after the sidebar, the page's sides, the list and its gap.
    expect(least - (15.625 + 5.5 + 15.75) * rem).toBeGreaterThanOrEqual(TOPIC_MIN_REM * rem);
    expect(roomForSidebar(least, rem)).toBe(true);
  }
  expect(roomForTopics(973, 16)).toBe(false);
  expect(roomForTopics(974, 16)).toBe(true);
});
