// SPDX-License-Identifier: AGPL-3.0-or-later
// Which date the Done stamp shows.
import { expect, test } from "vitest";
import { stampDate } from "./finish-date";

const DEC_13 = Date.UTC(2026, 11, 13) / 86_400_000;
const DEC_14 = DEC_13 + 1;

test("the library's day, when it held at the finish, is known at once and wins", () => {
  expect(stampDate({ held: DEC_13, session: null, readSince: null })).toBe(DEC_13);
  expect(stampDate({ held: DEC_13, session: DEC_13, readSince: DEC_14 })).toBe(DEC_13);
});

test("past a midnight or a zone change, the stamp waits for the session's own date", () => {
  expect(stampDate({ held: null, session: null, readSince: null })).toBeNull();
  expect(stampDate({ held: null, session: DEC_14, readSince: null })).toBe(DEC_14);
});
