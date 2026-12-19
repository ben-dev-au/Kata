// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { cardWords, comesRound, dayText, mainNumber, newWords, readMain } from "./card";
import type { Totals } from "./totals";

const TOTALS: Totals = { dueCards: 0, due: 0, fresh: 0, started: 0, newCards: 0, newLeft: 0, reviewedToday: 0, total: 10, mastered: 4, learning: 2, unreviewed: 4, lastStudied: null, changed: 0, learnBy: null, nextDue: null };

test("the_main_number_is_cards_left_or_about_how_many_minutes", () => {
  const totals = { ...TOTALS, dueCards: 4, due: 7, fresh: 2 };
  // Only what is due: new cards share the day's slots, so they are said apart (decision 161).
  expect(mainNumber(totals, "cards")).toBe(totals.dueCards);
  // Prompts, three a minute: (7 + 2) / 3.
  expect(mainNumber(totals, "minutes")).toBe(3);
  expect(mainNumber({ ...TOTALS, fresh: 1 }, "minutes")).toBe(1);
  expect(mainNumber(TOTALS, "minutes")).toBe(0);
});

test("only_minutes_is_kept_as_minutes", () => {
  expect(readMain("minutes")).toBe("minutes");
  expect(readMain("cards")).toBe("cards");
  expect(readMain(null)).toBe("cards");
  expect(readMain("hours")).toBe("cards");
});

test("a_resting_deck_comes_round_tomorrow_on_a_weekday_or_a_date", () => {
  const now = new Date(2026, 11, 14, 21, 0).getTime();
  expect(comesRound(new Date(2026, 11, 15, 2, 0).getTime(), now)).toBe("tomorrow");
  expect(comesRound(new Date(2026, 11, 17, 9, 0).getTime(), now)).toBe(new Date(2026, 11, 17).toLocaleDateString("en-AU", { weekday: "short" }));
  expect(comesRound(new Date(2027, 0, 14, 9, 0).getTime(), now)).toBe(new Date(2027, 0, 14).toLocaleDateString("en-AU", { day: "numeric", month: "short" }));
  expect(comesRound(new Date(2026, 11, 14, 23, 0).getTime(), now)).toBe("later today");
});

test("the_card_in_words_says_what_its_marks_show", () => {
  expect(cardWords("Biology", { ...TOTALS, dueCards: 3, due: 3, fresh: 2, reviewedToday: 5, learnBy: "2027-02-10" }, 2, null)).toBe(
    `Biology, 2 decks inside, 3 due, 2 new, about 2 min, 5 done today, 4 of 10 mastered, 2 learning, learn by ${new Date(2027, 1, 10).toLocaleDateString("en-AU", { day: "numeric", month: "long" })}`,
  );
  expect(cardWords("Rest", { ...TOTALS, reviewedToday: 4 }, 0, "tomorrow")).toBe("Rest, done today, next review tomorrow, 4 of 10 mastered, 2 learning");
  expect(cardWords("Rest", TOTALS, 0, "Thu")).toBe("Rest, resting, next review Thu, 4 of 10 mastered, 2 learning");
  expect(cardWords("Empty", { ...TOTALS, total: 0, mastered: 0, learning: 0, unreviewed: 0 }, 0, null)).toBe("Empty, no cards yet");
});

test("a_day_number_reads_as_its_date", () => {
  expect(dayText(0)).toBe("1970-01-01");
  expect(dayText(20_801)).toBe("2026-12-14");
});

test("new cards say up to, while other decks could take the day's slots", () => {
  expect(newWords(TOTALS)).toBe("");
  expect(newWords({ ...TOTALS, fresh: 1200, newCards: 1200 })).toBe("up to 1,200 new");
  // Begun today, they need no slot: this deck asks them whatever else is studied.
  expect(newWords({ ...TOTALS, fresh: 3, started: 3 })).toBe("3 new");
  expect(cardWords("Biology", { ...TOTALS, fresh: 5, newCards: 5 }, 0, null)).toContain("0 due, up to 5 new, about 2 min");
});
