// SPDX-License-Identifier: AGPL-3.0-or-later
// Days on real clock-change days in the made-up library, as the core's
// `clock_changes.rs` tells them: every edge is that day's own midnight in
// the zone, never one found by adding 24 hours. The made-up library's
// fixed intervals stand in for the core's memory model, so a card is made
// due at an exact instant here as there.
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Day, PromptRef, StudyQuery } from "./api";
import { FakeCore } from "./fake";

const SYDNEY = "Australia/Sydney";
const DAY_MS = 86_400_000;
/** How long after an Easy answer the made-up library makes a prompt due. */
const EASY_MS = 8 * DAY_MS;

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
});

afterEach(() => {
  vi.useRealTimers();
});

const at = (instant: string) => Date.parse(instant);

/** A library with one deck, on a clock set to `start`. */
async function library(start: string): Promise<[FakeCore, string]> {
  vi.setSystemTime(at(start));
  const core = new FakeCore({ specs: [] });
  return [core, await core.createDeck("Words", null)];
}

/** A card answered Easy so that its front falls due at `due`. */
function dueAt(core: FakeCore, deck: string, front: string, due: string): PromptRef {
  const prompt = { card: core.addCard(deck, "basic", front, "?"), key: "front" };
  core.answerElsewhere(prompt, "easy", 5_000, at(due) - EASY_MS);
  return prompt;
}

/** Today in `zone` at `instant`, with the clock moved there. */
function dayAt(instant: string, zone = SYDNEY): Day {
  vi.setSystemTime(at(instant));
  return { zone, now: Date.now() };
}

async function early(core: FakeCore, day: Day): Promise<PromptRef[]> {
  const query: StudyQuery = { scope: { kind: "all" }, mode: "flip", day, cards: null, ask: "early" };
  return (await core.study(query, null, 50)).prompts.map((p) => p.view.prompt);
}

test("study early reaches the end of a holiday across the April change", async () => {
  const [core, deck] = await library("2026-01-01T09:00:00+11:00");
  const lastHour = dueAt(core, deck, "Last hour", "2026-04-05T23:30:00+10:00");
  dueAt(core, deck, "After", "2026-04-06T00:30:00+10:00");
  await core.setSetting("holidays", JSON.stringify([{ from: "2026-04-04", to: "2026-04-05" }]));
  const today = dayAt("2026-04-03T09:00:00+11:00");
  expect((await core.today(today)).early).toEqual([lastHour]);
  expect(await early(core, today)).toEqual([lastHour]);
});

test("study early starts at a holiday's first midnight across the October change", async () => {
  const [core, deck] = await library("2026-09-01T09:00:00+10:00");
  dueAt(core, deck, "Before", "2026-10-04T23:30:00+11:00");
  const firstHour = dueAt(core, deck, "First hour", "2026-10-05T00:30:00+11:00");
  await core.setSetting("holidays", JSON.stringify([{ from: "2026-10-05", to: "2026-10-06" }]));
  await core.setSetting("daily_minutes", "20");
  const today = dayAt("2026-10-03T09:00:00+10:00");
  expect((await core.today(today)).early).toEqual([firstHour]);
  expect(await early(core, today)).toEqual([firstHour]);
});

test("a holiday ending on Lord Howe's 24.5-hour day reaches its own last midnight", async () => {
  const [core, deck] = await library("2026-01-01T09:00:00+11:00");
  const lastQuarter = dueAt(core, deck, "Last quarter hour", "2026-04-05T23:45:00+10:30");
  dueAt(core, deck, "After", "2026-04-06T00:15:00+10:30");
  await core.setSetting("holidays", JSON.stringify([{ from: "2026-04-04", to: "2026-04-05" }]));
  const today = dayAt("2026-04-03T09:00:00+11:00", "Australia/Lord_Howe");
  expect((await core.today(today)).early).toEqual([lastQuarter]);
});

test("the last days read a card's recall at the date's own midnight across a change", async () => {
  // In the made-up library a prompt due by the date's morning stands for one likely forgotten by it.
  const [core, deck] = await library("2026-03-01T09:00:00+11:00");
  const weak = dueAt(core, deck, "Weak", "2026-04-05T23:30:00+10:00");
  dueAt(core, deck, "Strong", "2026-04-06T00:30:00+10:00");
  await core.setDeckCourse(deck, { assessments: ["2026-04-06"] });
  await core.setSetting("daily_minutes", "30");
  const today = dayAt("2026-04-04T09:00:00+11:00");
  expect((await core.today(today)).offered).toEqual([weak]);
});

test("a holiday's dates are read in the zone the device is in now (decision 104)", async () => {
  const [core] = await library("2026-04-01T09:00:00+11:00");
  // Set while in Sydney; 10 April is a holiday on New York's 10 April, though Sydney's has ended.
  await core.setSetting("holidays", JSON.stringify([{ from: "2026-04-10", to: "2026-04-10" }]));
  const inNewYork = dayAt("2026-04-11T10:00:00+10:00", "America/New_York");
  expect((await core.today(inNewYork)).holidayUntil).toBe(Date.UTC(2026, 3, 10) / 86_400_000);
  expect((await core.today(dayAt("2026-04-11T10:00:00+10:00"))).holidayUntil).toBeNull();
});

test("an assessment's date is read in the zone the device is in now (decision 104)", async () => {
  const [core, deck] = await library("2026-04-01T09:00:00+11:00");
  core.addCard(deck, "basic", "New", "?");
  // Set while in Sydney: 13 April is three days from New York's 10 April, but two from Sydney's 11th.
  await core.setDeckCourse(deck, { assessments: ["2026-04-13"] });
  await core.setSetting("daily_minutes", "30");
  expect((await core.today(dayAt("2026-04-11T10:00:00+10:00", "America/New_York"))).plans).toHaveLength(1);
  expect((await core.today(dayAt("2026-04-11T10:00:00+10:00"))).plans).toEqual([]);
});
