// SPDX-License-Identifier: AGPL-3.0-or-later
// Local days on real clock-change days, the same instants the core's own
// tests pin (`crates/kata-core/src/day.rs`), so the two agree.
import { expect, test } from "vitest";
import { dayIn, isZone, localDay, startOfDay } from "./zoned";

const HOUR_MS = 3_600_000;
const at = (text: string) => Date.parse(text);
/** `YYYY-MM-DD` as days since 1970. */
const day = (text: string) => Date.parse(`${text}T00:00:00Z`) / 86_400_000;

/** The day holding `instant` in `zone`, checked to run from `start` to `end` on `on`. */
function check(zone: string, instant: string, on: string, start: string, end: string): number {
  const found = dayIn(zone, at(instant));
  expect(found.localDay, `${zone} at ${instant}`).toBe(day(on));
  expect(found.start, `${zone} ${on} starts`).toBe(at(start));
  expect(found.end, `${zone} ${on} ends`).toBe(at(end));
  return found.end - found.start;
}

test("Sydney's April change makes a day of 25 hours", () => {
  expect(check("Australia/Sydney", "2026-04-05T12:00:00+10:00", "2026-04-05", "2026-04-05T00:00:00+11:00", "2026-04-06T00:00:00+10:00")).toBe(25 * HOUR_MS);
});

test("Sydney's October change makes a day of 23 hours", () => {
  expect(check("Australia/Sydney", "2026-10-04T01:59:59+10:00", "2026-10-04", "2026-10-04T00:00:00+10:00", "2026-10-05T00:00:00+11:00")).toBe(23 * HOUR_MS);
});

test("New York's November change makes a day of 25 hours", () => {
  expect(check("America/New_York", "2026-11-01T01:30:00-05:00", "2026-11-01", "2026-11-01T00:00:00-04:00", "2026-11-02T00:00:00-05:00")).toBe(25 * HOUR_MS);
});

test("Lord Howe's half-hour change makes a day of 24 and a half hours", () => {
  expect(check("Australia/Lord_Howe", "2026-04-05T09:00:00+10:30", "2026-04-05", "2026-04-05T00:00:00+11:00", "2026-04-06T00:00:00+10:30")).toBe(24.5 * HOUR_MS);
});

test("a day whose midnight is skipped starts at one", () => {
  // Santiago's clocks go on at midnight on 6 September 2026.
  expect(check("America/Santiago", "2026-09-06T01:00:00-03:00", "2026-09-06", "2026-09-06T01:00:00-03:00", "2026-09-07T00:00:00-03:00")).toBe(23 * HOUR_MS);
  const start = at("2026-09-06T01:00:00-03:00");
  expect(localDay("America/Santiago", start - 1)).toBe(day("2026-09-05"));
  expect(dayIn("America/Santiago", start - 1).end).toBe(start);
});

test("other days start at their own midnights", () => {
  expect(startOfDay("Australia/Sydney", day("2026-04-09"))).toBe(at("2026-04-09T00:00:00+10:00"));
  expect(startOfDay("Australia/Sydney", day("2026-03-30"))).toBe(at("2026-03-30T00:00:00+11:00"));
});

test("older linked names and any case are known; anything else isn't", () => {
  const now = at("2026-12-10T12:00:00Z");
  expect(dayIn("Asia/Calcutta", now).start).toBe(at("2026-12-10T00:00:00+05:30"));
  expect(isZone("australia/sydney")).toBe(true);
  for (const zone of ["Mars/Olympus_Mons", "", "Etc/Unknown", "+10:00", "Australia/Sydney "]) {
    expect(isZone(zone), zone).toBe(false);
  }
});
