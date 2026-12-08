// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { MAX_FIELD_BYTES } from "../core/api";
import { METER_FROM, meterShows, sizeWords } from "./size";

test("the_meter_shows_from_200_kb", () => {
  expect(METER_FROM).toBe(200 * 1024);
  expect(meterShows(METER_FROM - 1)).toBe(false);
  expect(meterShows(METER_FROM)).toBe(true);
});

test("the_meter_says_how_full_in_kb", () => {
  expect(sizeWords(212 * 1024)).toBe("212 KB of 256 KB");
  expect(sizeWords(212 * 1024 + 600)).toBe("213 KB of 256 KB");
  expect(sizeWords(MAX_FIELD_BYTES)).toBe("256 KB of 256 KB");
});
