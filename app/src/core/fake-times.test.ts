// SPDX-License-Identifier: AGPL-3.0-or-later
// The made-up core's answer times, on the same cases as the core's
// `the_remembered_share_is_priced_without_again_answers`,
// `again_answers_too_few_to_trust_scale_the_seen_time_as_fsrs_does` and
// `the_mean_of_recent_answers`.
import { expect, test } from "vitest";
import { answerTimes, type TodayAnswer } from "./fake-today";

/** `n` second answers to made-up cards, each after a first one a day before. */
function answers(n: number, durationMs: number, again: boolean, from: number): TodayAnswer[] {
  return Array.from({ length: n }, (_, i): TodayAnswer[] => [
    { card: `c${String(from + i)}`, key: "front", at: i, durationMs: 25_000, again: false, live: true },
    { card: `c${String(from + i)}`, key: "front", at: 1_000_000 + i, durationMs, again, live: true },
  ]).flat();
}

test("the remembered share is priced without Again answers", () => {
  const times = answerTimes([...answers(50, 8_000, false, 0), ...answers(50, 30_000, true, 50)]);
  expect([times.seenMs, times.rememberedMs, times.againMs]).toEqual([19_000, 8_000, 30_000]);
});

test("too few Again answers scale the remembered time, a minute at most", () => {
  expect(answerTimes(answers(50, 10_000, false, 0)).againMs).toBe(15_654);
  expect(answerTimes(answers(50, 50_000, false, 0)).againMs).toBe(60_000);
});

test("an answer over a minute and five times the usual is left out of the mean, but counts toward enough", () => {
  expect(answerTimes([...answers(50, 5_000, false, 0), ...answers(1, 3_600_000, false, 50)]).seenMs).toBe(5_000);
  expect(answerTimes([...answers(49, 12_000, false, 0), ...answers(1, 600_000, false, 49)]).seenMs).toBe(12_000);
  expect(answerTimes(answers(50, 3_600_000, false, 0)).seenMs).toBe(3_600_000);
});

test("a slow answer among slow ones counts in full", () => {
  expect(answerTimes([...answers(49, 60_000, false, 0), ...answers(1, 70_000, false, 49)]).seenMs).toBe(60_200);
});

test("answers are priced by the mean of recent ones, rounded down", () => {
  const times = answerTimes([...answers(50, 4_000, false, 0), ...answers(10, 34_000, false, 50)]);
  // The first answers (25 s each) are the new prompts' times; the second answers average 9 s.
  expect([times.seenMs, times.newMs]).toEqual([9_000, 25_000]);
  expect(answerTimes([...answers(50, 4_000, false, 0), ...answers(10, 34_000, false, 50), ...answers(1, 4_001, false, 60)]).seenMs).toBe(8_918);
});
