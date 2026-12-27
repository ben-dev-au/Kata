// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { asked, type CardFilter, chosen, cleared, leaveOut, narrow, NO_FILTER, setting, STATES, summary, tagLines } from "./filter";

const deckName = (id: string) => ({ a: "Anatomy", h: "Histology" })[id];
const filter = (some: Partial<CardFilter>): CardFilter => ({ ...NO_FILTER, ...some });

test("no_filter_asks_for_every_card", () => {
  expect(asked(NO_FILTER)).toEqual({});
  expect(chosen(NO_FILTER)).toEqual([]);
});

test("only_what_is_set_is_asked", () => {
  expect(asked(filter({ states: ["due"], suspended: "out" }))).toEqual({ states: ["due"], suspended: false });
  expect(asked(filter({ forgotten: true, suspended: "only" }))).toEqual({ forgotten: true, suspended: true });
  expect(asked(filter({ decks: ["a"], tags: ["exam"], kinds: ["cloze"] }))).toEqual({ decks: ["a"], tags: ["exam"], kinds: ["cloze"] });
});

test("progress_starts_all_ticked_and_leaves_out_what_is_unticked", () => {
  const without = leaveOut(null, STATES, "mastered");
  expect(without).toEqual(["due", "learning", "new"]);
  expect(leaveOut(without, STATES, "mastered"), "all ticked again is no filter").toBeNull();
  expect(["due", "learning", "new"].reduce<ReturnType<typeof leaveOut<string>>>((now, s) => leaveOut(now, STATES, s), without)).toEqual([]);
});

test("decks_start_on_all_and_ticking_narrows", () => {
  expect(narrow(null, ["a", "h"], true)).toEqual(["a", "h"]);
  expect(narrow(["a", "h"], ["a"], false)).toEqual(["h"]);
  expect(narrow(["a"], ["a", "h"], true), "each once").toEqual(["a", "h"]);
  expect(narrow(["h"], ["h"], false), "none ticked is all again").toBeNull();
});

test("each_line_says_what_it_is_set_to", () => {
  const says = (kind: Parameters<typeof setting>[0], some: Partial<CardFilter>) => setting(kind, filter(some), deckName);
  expect(says("states", {})).toBe("All");
  expect(says("states", { states: ["due", "learning", "new"] })).toBe("All but mastered");
  expect(says("states", { states: ["new", "due"] })).toBe("Due and new");
  expect(says("states", { states: ["due"] })).toBe("Due only");
  expect(says("states", { states: [] })).toBe("None");
  expect(says("kinds", { kinds: ["basic", "cloze", "typed"] })).toBe("Basic, cloze and typed");
  expect(says("kinds", { kinds: ["basic", "reversed", "cloze", "typed", "picture"] })).toBe("All but multiple choice");
  expect(says("decks", {})).toBe("All");
  expect(says("decks", { decks: ["h"] })).toBe("Histology");
  expect(says("decks", { decks: ["gone"] })).toBe("A deleted deck");
  expect(says("decks", { decks: ["a", "h"] })).toBe("2 decks");
  expect(says("tags", { tags: ["exam"] })).toBe("exam");
  expect(says("tags", { tags: ["exam", "tricky"] })).toBe("2 tags");
  expect(says("forgotten", {})).toBe("Any");
  expect(says("forgotten", { forgotten: true })).toBe("Only these");
  expect(says("suspended", {})).toBe("Shown");
  expect(says("suspended", { suspended: "out" })).toBe("Left out");
  expect(says("suspended", { suspended: "only" })).toBe("Only these");
});

test("what_is_filtered_says_so_on_its_own", () => {
  const all = filter({ states: [], kinds: [], decks: ["a"], tags: ["exam"], forgotten: true, suspended: "out" });
  expect(chosen(all).map((kind) => summary(kind, all, deckName))).toEqual(["No progress ticked", "Anatomy", "No type ticked", "exam", "Often forgotten", "None suspended"]);
  expect(summary("suspended", filter({ suspended: "only" }), deckName)).toBe("Suspended only");
  expect(summary("states", filter({ states: ["due"] }), deckName)).toBe("Due only");
});

test("a_tag_chosen_is_one_line_however_the_cards_now_write_it", () => {
  // The line keeps the tag as chosen, so unticking it takes it away, and says it as the cards do.
  const lines = tagLines(["cells", "exam", "οσ"], ["Cells", "ΟΣ"]);
  expect(lines.map(({ tag, name }) => [tag, name])).toEqual([["Cells", "cells"], ["exam", "exam"], ["ΟΣ", "οσ"]]);
  // Unticked, each is the same line still: the keyboard stays on it.
  expect(tagLines(["cells", "exam", "οσ"], []).map((l) => l.id)).toEqual(lines.map((l) => l.id));
  // One no card has now stays, to be unticked.
  expect(tagLines(["exam"], ["old"])).toEqual([{ id: "exam", name: "exam", tag: "exam" }, { id: "old", name: "old", tag: "old" }]);
});

test("a_cross_takes_away_one_filter", () => {
  const two = filter({ states: ["due"], forgotten: true });
  expect(chosen(two)).toEqual(["states", "forgotten"]);
  expect(cleared(two, "states")).toEqual(filter({ forgotten: true }));
});
