// SPDX-License-Identifier: AGPL-3.0-or-later
// Which date the Done stamp shows.
import { expect, test } from "vitest";
import { stampDate } from "./finish-date";

const DEC_13 = Date.UTC(2026, 11, 13) / 86_400_000;
const DEC_14 = DEC_13 + 1;

test("the library's day, when it held at the finish, is known at once and wins", () => {
  expect(stampDate({ held: DEC_13, session: null, settled: false, readSince: null })).toBe(DEC_13);
  expect(stampDate({ held: DEC_13, session: DEC_13, settled: false, readSince: DEC_14 })).toBe(DEC_13);
});

test("past a midnight or a zone change, the stamp waits for the session's own date", () => {
  expect(stampDate({ held: null, session: null, settled: false, readSince: null })).toBeNull();
  expect(stampDate({ held: null, session: DEC_14, settled: false, readSince: null })).toBe(DEC_14);
});

test("the library's next day stands in only once the session's finish has settled without its own date", () => {
  // The library read again before the session's own finish was read: wait for it.
  expect(stampDate({ held: null, session: null, settled: false, readSince: DEC_14 })).toBeNull();
  // That read failed: the library's first day since the finish stands in.
  expect(stampDate({ held: null, session: null, settled: true, readSince: DEC_14 })).toBe(DEC_14);
  // Settled, but the library hasn't read since: still waiting.
  expect(stampDate({ held: null, session: null, settled: true, readSince: null })).toBeNull();
});
