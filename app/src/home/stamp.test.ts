// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { spokenDate, stampText } from "./stamp";

test("a stamp is the short day, date and month in capitals", () => {
  expect(stampText(new Date(2026, 11, 3))).toBe("THU 3 DEC");
  expect(stampText(new Date(2027, 0, 31))).toBe("SUN 31 JAN");
});

test("its spoken name is the whole date", () => {
  expect(spokenDate(new Date(2026, 11, 3))).toBe("Thursday 3 December");
  expect(spokenDate(new Date(2027, 4, 1))).toBe("Saturday 1 May");
});
