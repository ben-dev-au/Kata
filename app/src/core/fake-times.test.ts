// SPDX-License-Identifier: AGPL-3.0-or-later
// The made-up core's answer times, on the same cases as the core's
// `the_remembered_share_is_priced_without_again_answers`,
// `again_answers_too_few_to_trust_scale_the_seen_time_as_fsrs_does` and
// `the_mean_of_recent_answers`.
import { expect, test } from "vitest";
import { answerTimes, deckTimes, type TodayAnswer } from "./fake-today";

/** `n` second answers to made-up cards, each after a first one a day before. */
function answers(n: number, durationMs: number, again: boolean, from: number): TodayAnswer[] {
  return Array.from({ length: n }, (_, i): TodayAnswer[] => [
    { card: `c${String(from + i)}`, key: "front", at: i, durationMs: 25_000, again: false, live: true, deck: "d" },
    { card: `c${String(from + i)}`, key: "front", at: 1_000_000 + i, durationMs, again, live: true, deck: "d" },
  ]).flat();
}

test("the remembered share is priced without Again answers", () => {
  const times = answerTimes([...answers(50, 8_000, false, 0), ...answers(50, 30_000, true, 50)]);
  expect([times.seenMs, times.rememberedMs, times.againMs]).toEqual([19_000, 8_000, 30_000]);
});

test("too few remembered answers among enough seen ones take the Again share out of the seen mean, as the core's do", () => {
  // 49 at 8 s and 20 Again at 40 s: a seen mean of 17,275 ms, of which a remembered answer takes
  // 17,275 x 69 x 1238 / (49 x 1238 + 20 x 1938) as FSRS's Again answers take 19.38 s to a Good's 12.38 s.
  const times = answerTimes([...answers(49, 8_000, false, 0), ...answers(20, 40_000, true, 49)]);
  expect([times.seenMs, times.rememberedMs]).toEqual([17_275, 14_842]);
  expect(answerTimes([...answers(50, 8_000, false, 0), ...answers(20, 40_000, true, 50)]).rememberedMs).toBe(8_000);
  // Fewer than 50 seen answers keep the default.
  expect(answerTimes([...answers(20, 8_000, false, 0), ...answers(20, 40_000, true, 20)]).rememberedMs).toBe(10_000);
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

/** `n` answers in `deck`, made-up cards from `from`, each taking `durationMs`: first answers, or second ones a day after a 25 s first. */
function inDeck(deck: string, n: number, durationMs: number, from: number, first = true): TodayAnswer[] {
  return Array.from({ length: n }, (_, i): TodayAnswer[] => {
    const card = `${deck}${String(from + i)}`;
    const answer = { card, key: "front", at: 2_000_000 + from + i, durationMs, again: false, live: true, deck };
    return first ? [answer] : [{ ...answer, at: from + i, durationMs: 25_000 }, answer];
  }).flat();
}

test("a deck's times blend its own answers with everyone's, as the core's do", () => {
  // Everyone's first answers: (10 x 5 + 10 x 45 + 3 x 25) / 23 = 25 s. The slow deck's thirteen, its three seen
  // cards' 25 s firsts among them, beside five of everyone's: (10 x 45 + 3 x 25 + 5 x 25) / 18. Everyone's seen
  // answers are too few to measure, so a deck's stay at the 10 s default.
  const times = deckTimes([...inDeck("quick", 10, 5_000, 0), ...inDeck("slow", 10, 45_000, 100), ...inDeck("slow", 3, 40_000, 200, false)]);
  expect(times.overall.newMs).toBe(25_000);
  expect(times.of("slow").newMs).toBe(36_111);
  expect(times.of("slow").rememberedMs).toBe(10_000);
  expect(times.of("none")).toBe(times.overall);
});

test("one stray answer can't set its own deck's usual", () => {
  // Two established decks of different speeds, so b's one hour-long answer is blended with everyone's: everyone's
  // usual is 25 s (the middle of 41) and their mean 20 s (the hour left out). Beside five of everyone's at 25 s,
  // b's usual is 25 s, its answer distracted, so it takes everyone's mean.
  const times = deckTimes([...inDeck("a", 20, 25_000, 0), ...inDeck("c", 20, 15_000, 200), ...inDeck("b", 1, 3_600_000, 100)]);
  expect(times.of("b").usual.newMs).toBe(25_000);
  expect(times.of("b").newMs).toBe(20_000);
});

/** `n` first answers in `deck`, made-up cards from `from`, `ms` taking turns. */
function firsts(deck: string, n: number, ms: number[], from: number): TodayAnswer[] {
  return Array.from({ length: n }, (_, i) => ({ card: `${deck}${String(from + i)}`, key: "front", at: 3_000_000 + from + i, durationMs: ms[i % ms.length] ?? 0, again: false, live: true, deck }));
}

test("decks of one speed keep everyone's price, as the core's do", () => {
  // Their 2 s apart is less than twenty answers spread 10 s either way give alone: everyone's weigh 500.
  const times = deckTimes([...firsts("a", 20, [10_000, 30_000], 0), ...firsts("b", 20, [12_000, 32_000], 100)]);
  expect(times.overall.newMs).toBe(21_000);
  expect(times.of("b").newMs).toBe(21_038);
});

test("decks that clearly differ keep their own price, as the core's do", () => {
  const times = deckTimes([...firsts("a", 20, [5_000, 6_000], 0), ...firsts("b", 20, [40_000, 42_000], 100)]);
  expect(times.overall.newMs).toBe(23_250);
  expect(times.of("b").newMs).toBe(37_450);
});
