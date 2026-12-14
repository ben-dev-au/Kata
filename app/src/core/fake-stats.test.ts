// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { statsOf, type StatsPrompt } from "./fake-stats";
import { dayIn } from "./zoned";

const DAY = 86_400_000;
const T0 = Date.UTC(2026, 11, 1, 12);
const today = dayIn("UTC", T0 + 10 * DAY);
const local = (n: number) => dayIn("UTC", T0 + n * DAY).localDay;
const stats = (prompts: StatsPrompt[]) => statsOf({ answers: [], prompts, due: [], seenMs: 10_000, dailyMinutes: null }, today);

test("a_card_is_mastered_while_every_prompt_it_asks_is_strong", () => {
  const front: StatsPrompt = { card: "a", answers: [{ at: T0, strong: true }], drawnStrong: null };
  const back: StatsPrompt = { card: "a", answers: [{ at: T0 + 2 * DAY, strong: true }, { at: T0 + 5 * DAY, strong: false }], drawnStrong: null };
  // Strong together from day 2 to day 5.
  expect(stats([front, back]).mastered).toEqual([
    [local(2), 1],
    [local(5), 0],
  ]);
});

test("mastered_counts_each_day_once_at_its_end", () => {
  const prompts: StatsPrompt[] = [
    { card: "a", answers: [{ at: T0, strong: true }], drawnStrong: null },
    { card: "b", answers: [{ at: T0 + 1_000, strong: true }], drawnStrong: null },
    { card: "c", answers: [{ at: T0 + 3 * DAY, strong: true }], drawnStrong: null },
    // Strong and weak again within a day leaves that day's count as it was.
    { card: "d", answers: [{ at: T0 + 3 * DAY + 1_000, strong: true }, { at: T0 + 3 * DAY + 2_000, strong: false }], drawnStrong: null },
  ];
  expect(stats(prompts).mastered).toEqual([
    [local(0), 2],
    [local(3), 3],
  ]);
});

test("a_prompt_drawn_strong_counts_from_when_it_was_drawn", () => {
  expect(stats([{ card: "a", answers: [], drawnStrong: { since: T0 + DAY } }]).mastered).toEqual([[local(1), 1]]);
});

test("no_answers_give_empty_stats", () => {
  const empty = stats([]);
  expect(empty.mastered).toEqual([]);
  expect(empty.studied).toEqual(Array.from({ length: 30 }, () => 0));
  expect(empty.rightFirstTime).toBeNull();
  expect(empty.nextWeek.map((d) => d.prompts)).toEqual([0, 0, 0, 0, 0, 0, 0]);
});
