// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { holidayDates, longDate, WEEKDAYS } from "./time";

test("dates_read_as_words", () => {
  expect(longDate("2027-02-01")).toBe("1 February 2027");
  expect(holidayDates({ from: "2027-01-04", to: "2027-01-08" })).toBe("4 January to 8 January 2027");
  expect(holidayDates({ from: "2026-12-28", to: "2027-01-03" })).toBe("28 December 2026 to 3 January 2027");
  expect(holidayDates({ from: "2027-01-04", to: "2027-01-04" })).toBe("4 January 2027");
});

test("weekdays_run_monday_to_sunday_as_the_core_numbers_them", () => {
  expect(WEEKDAYS.map(([day, short]) => `${String(day)} ${short}`)).toEqual(["1 Mon", "2 Tue", "3 Wed", "4 Thu", "5 Fri", "6 Sat", "7 Sun"]);
});
