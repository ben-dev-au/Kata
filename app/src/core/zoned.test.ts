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

test("a clock change back across midnight keeps the day the clock reached first", () => {
  // St John's clocks went back at 00:01 on 4 November 2007: 00:00, then 23:01 of the day before.
  expect(check("America/St_Johns", "2007-11-04T03:00:00Z", "2007-11-04", "2007-11-04T00:00:00-02:30", "2007-11-05T00:00:00-03:30")).toBe(25 * HOUR_MS);
  const before = dayIn("America/St_Johns", at("2007-11-04T00:00:00-02:30") - 1);
  expect([before.localDay, before.end]).toEqual([day("2007-11-03"), at("2007-11-04T00:00:00-02:30")]);
});

test("a jump across midnight not on the hour starts the day at the jump", () => {
  // Toronto's clocks jumped from 23:30 to 00:30 on 30 March 1919.
  check("America/Toronto", "1919-03-31T04:30:00Z", "1919-03-31", "1919-03-31T04:30:00Z", "1919-04-01T00:00:00-04:00");
});

test("every instant lies in its own day, and days follow on", () => {
  const holds = (zone: string, t: number) => {
    const found = dayIn(zone, t);
    const where = `${zone} at ${new Date(t).toISOString()}`;
    expect(found.start <= t && t < found.end, where).toBe(true);
    expect(dayIn(zone, found.start), `${where}: its start`).toEqual(found);
    const next = dayIn(zone, found.end);
    expect(next.start, `${where}: the next day follows on`).toBe(found.end);
    expect(next.localDay, `${where}: dates go forward`).toBeGreaterThan(found.localDay);
  };
  const zones: [string, string][] = [
    ["America/St_Johns", "2007-01-01T00:00:00Z"],
    ["Australia/Sydney", "2026-01-01T00:00:00Z"],
    ["Australia/Lord_Howe", "2026-01-01T00:00:00Z"],
    ["America/Santiago", "2026-01-01T00:00:00Z"],
    ["America/Havana", "2026-01-01T00:00:00Z"],
    ["Pacific/Apia", "2011-01-01T00:00:00Z"],
    ["America/Toronto", "1919-01-01T00:00:00Z"],
    ["America/Nassau", "1919-01-01T00:00:00Z"],
  ];
  for (const [zone, from] of zones) {
    for (let step = 0; step < (366 * 24 * 60) / 47; step += 1) {
      holds(zone, at(from) + step * 47 * 60_000 + (step % 60_000));
    }
  }
  for (let minute = 0; minute < 3 * 24 * 60; minute += 1) {
    holds("America/St_Johns", at("2007-11-03T00:00:00Z") + minute * 60_000);
  }
});
