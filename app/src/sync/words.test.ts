// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { aheadWords, isTrouble, previewLines, sizeWords } from "./words";

const DAY_MS = 86_400_000;

test("how_far_ahead_is_said_roughly", () => {
  expect(aheadWords(DAY_MS + 3_600_000)).toBe("1 day");
  expect(aheadWords(3 * DAY_MS + 3_600_000)).toBe("3 days");
  expect(aheadWords(20 * DAY_MS)).toBe("3 weeks");
  expect(aheadWords(100 * DAY_MS)).toBe("3 months");
  expect(aheadWords(366 * DAY_MS)).toBe("1 year");
  expect(aheadWords(3 * 365 * DAY_MS)).toBe("3 years");
});

test("sizes_are_said_in_the_units_finder_uses", () => {
  expect(sizeWords(900)).toBe("900 bytes");
  expect(sizeWords(1)).toBe("1 byte");
  expect(sizeWords(2_500_000)).toBe("2.5 MB");
  expect(sizeWords(3_000_000)).toBe("3 MB");
  expect(sizeWords(150_400)).toBe("150 KB");
  expect(sizeWords(1_250_000_000)).toBe("1.3 GB");
});

test("a_preview_says_only_what_it_changes", () => {
  const none = { answers: 0, restoredAnswers: 0, edits: 0, added: 0, deleted: 0, settings: 0, missingImages: 0 };
  expect(previewLines(none)).toEqual(["Nothing has changed since then."]);
  // Only an answer undone since, before the point: the rewind gives it back.
  expect(previewLines({ ...none, restoredAnswers: 2 })).toEqual(["Gives back 2 answers undone since."]);
  expect(previewLines({ ...none, answers: 1, added: 3, missingImages: 2 })).toEqual([
    "Undoes 1 answer.",
    "Removes 3 cards, decks or collections made since.",
    "Can't bring back 2 images: they're no longer on this device.",
  ]);
  expect(previewLines({ ...none, edits: 2, deleted: 1, settings: 1 })).toEqual([
    "Sets back 2 changes to cards, decks or collections.",
    "Brings back 1 card, deck or collection deleted since.",
    "Sets back 1 setting.",
  ]);
});

test("trouble_is_the_states_that_need_something_done", () => {
  for (const kind of ["newerKata", "damaged", "notDownloaded", "folderGone", "diskFull", "failed"] as const) {
    expect(isTrouble(kind)).toBe(true);
  }
  for (const kind of ["off", "starting", "waitingForIcloud", "syncing", "synced", "waiting"] as const) {
    expect(isTrouble(kind)).toBe(false);
  }
});
