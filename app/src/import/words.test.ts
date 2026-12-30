// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import type { ImportPlan } from "../core/api";
import { AGAIN_WAYS, againCounts, editedWords, finishWords, importLabel, keptWords, plural, restoresWords, size, staying, stateWords } from "./words";

/** A made-up plan of `cards`, with `again` counts when the file matched. */
function plan(cards: number, again: ImportPlan["again"] = null, chosen: ImportPlan["chosen"] = "update"): ImportPlan {
  return {
    version: 1,
    file: "made-up.apkg",
    source: "Anki",
    collections: [{ id: null, name: "made-up" }],
    cards,
    rows: [],
    cardsAt: [],
    types: [],
    checks: [],
    inFile: { reviews: 0, images: 0 },
    content: { removed: 0, readAsText: 0 },
    progress: { new: 0, review: 0, learning: 0, suspended: 0, partlySuspended: 0, answers: 0 },
    media: { images: 0, sounds: 0, keptBytes: 0, notKept: [] },
    again,
    chosen,
    skipped: [],
    columns: null,
    comesBack: [],
  };
}

const AGAIN = { same: 10, changed: 3, toRead: 13, toUpdate: 3, toReplace: 3, toAddTo: 0, added: 2, newAnswers: 0, editedInKata: 0, deletedInKata: 0 };

test("the_import_button_says_what_it_writes", () => {
  expect(importLabel(plan(1))).toBe("Import 1 card");
  expect(importLabel(plan(1_200))).toBe("Import 1,200 cards");
  expect(importLabel(plan(0))).toBeNull();
  expect(importLabel(plan(5, AGAIN))).toBe("Add 2, update 3");
  expect(importLabel(plan(5, AGAIN, "replace"))).toBe("Add 2, update 3");
  expect(importLabel(plan(2, AGAIN, "addNewOnly"))).toBe("Add 2 cards");
  expect(importLabel(plan(15, AGAIN, "readAgain"))).toBe("Add 2, read 13 again");
  expect(importLabel(plan(1, { ...AGAIN, added: 0, toRead: 1 }, "readAgain"))).toBe("Read 1 card again");
  expect(importLabel(plan(3, { ...AGAIN, added: 0 }))).toBe("Update 3 cards");
  expect(importLabel(plan(0, { ...AGAIN, added: 0 }, "addNewOnly"))).toBeNull();
});

test("a_card_edited_here_counts_where_it_is_written_and_not_where_it_stays", () => {
  // Three changed in the file, one of them edited here, and one more edited alone.
  const edited = { ...AGAIN, added: 0, toUpdate: 2, toReplace: 4, editedInKata: 2 };
  expect(importLabel(plan(2, edited))).toBe("Update 2 cards");
  expect(importLabel(plan(4, edited, "replace"))).toBe("Update 4 cards");
  const alone = { ...edited, changed: 0, toUpdate: 0, toReplace: 1 };
  expect(importLabel(plan(0, alone))).toBeNull();
  expect(importLabel(plan(1, alone, "replace"))).toBe("Update 1 card");
});

test("pictures_that_gain_questions_count_where_only_new_cards_come_in", () => {
  const more = { ...AGAIN, toAddTo: 1 };
  expect(importLabel(plan(3, more, "addNewOnly"))).toBe("Add 2, update 1");
  expect(importLabel(plan(1, { ...more, added: 0 }, "addNewOnly"))).toBe("Update 1 card");
  expect(againCounts(plan(3, more), "update").update).toBe(3);
  const says = (again: ImportPlan["again"]) => AGAIN_WAYS.find((way) => way.choice === "addNewOnly")?.says(plan(3, again));
  expect(says(AGAIN)).toBe("Only new cards come in. Cards already here stay as they are.");
  expect(says(more)).toBe("Only new cards come in, and new parts of a picture join its card. Everything else already here stays as it is.");
});

test("an_import_of_only_new_reviews_still_offers_its_button", () => {
  const answersOnly = { ...AGAIN, added: 0, changed: 0, toUpdate: 0, toReplace: 0, newAnswers: 4 };
  expect(importLabel(plan(2, answersOnly))).toBe("Bring in 4 reviews");
  expect(importLabel(plan(1, { ...answersOnly, newAnswers: 1 }, "replace"))).toBe("Bring in 1 review");
  expect(importLabel(plan(0, { ...answersOnly, newAnswers: 0 }))).toBeNull();
});

test("counts_and_sizes_read_as_words", () => {
  expect(plural(1, "row")).toBe("1 row");
  expect(plural(2_500, "row")).toBe("2,500 rows");
  expect(size(48_000)).toBe("48 KB");
  expect(size(1_250_000_000)).toBe("1.3 GB");
});

test("the bar's figures and its button come to every card of the file", () => {
  const all = { path: [], total: 20, stays: 4 } as unknown as ImportPlan["rows"][number];
  // Of the twelve that come in, two are added and three changed: the rest bring only reviews.
  const again = { ...plan(12, AGAIN), rows: [all] };
  expect(staying(again)).toEqual({ out: 4, here: 11 });
  expect(staying({ ...plan(12), rows: [all] })).toEqual({ out: 4, here: 4 });
});

test("the_plan_names_what_importing_restores_from_archived", () => {
  expect(restoresWords([])).toBe("");
  expect(restoresWords(["Biology"])).toBe("Importing restores Biology from Archived.");
  expect(restoresWords(["Biology", "Cells"])).toBe("Importing restores Biology and Cells from Archived.");
  expect(restoresWords(["Biology", "Cells", "Organelles"])).toBe("Importing restores Biology, Cells and Organelles from Archived.");
});

test("what becomes of cards edited here is true for each way in", () => {
  const edited = { ...AGAIN, changed: 0, editedInKata: 1 };
  expect(editedWords(plan(5, edited, "readAgain"))).toBe("1 card you've edited here keeps your edit.");
  expect(editedWords(plan(5, { ...edited, editedInKata: 2 }))).toBe("2 cards you've edited here keep your edit.");
  expect(editedWords(plan(5, edited, "replace"))).toBe("1 card you've edited here takes Anki's version.");
  expect(editedWords(plan(5, edited, "addNewOnly"))).toBe("");
  expect(editedWords(plan(5, AGAIN))).toBe("");
});

test("a stopped import is finished by the same way in", () => {
  expect(finishWords("update")).toBe("To bring in the rest, import the same file again.");
  expect(finishWords("readAgain")).toBe("To bring in the rest, import the same file again and choose Read every card again.");
});

test("a card's row says how it stands, but not that all are new", () => {
  expect(stateWords({ state: "new", why: null }, plan(1))).toBe("");
  expect(stateWords({ state: "new", why: null }, plan(1, AGAIN))).toBe("New");
  expect(stateWords({ state: "changed", why: null }, plan(1, AGAIN))).toBe("Changed in Anki");
  expect(stateWords({ state: "skipped", why: "noCloze" }, plan(1))).toBe("No cloze in it");
});

test("what is said of cards settled together is what became of them", () => {
  expect(keptWords(12, 12, "back")).toBe("12 cards kept");
  expect(keptWords(14, 13, "front")).toBe("13 cards kept, 1 given a front");
  expect(keptWords(2, 0, "front")).toBe("2 cards given a front");
  // One kept as it is was given nothing.
  expect(keptWords(1, 1, null)).toBe("1 card kept");
});
