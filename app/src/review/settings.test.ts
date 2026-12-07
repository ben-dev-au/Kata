// SPDX-License-Identifier: AGPL-3.0-or-later
import { beforeEach, expect, test } from "vitest";
import { SETTINGS_KEY, StudySettings } from "./settings.svelte";

beforeEach(() => {
  localStorage.clear();
});

test("defaults_are_decisions_49_and_50", () => {
  const settings = new StudySettings();
  expect(settings.buttons).toBe(2);
  expect(settings.retry).toBe(true);
  expect(settings.accents).toBe("count");
  expect(settings.cards).toEqual({ flip: null, typed: 20, multiple_choice: 20, match: 20, cram: null });
});

test("a_choice_is_kept_after_a_restart", () => {
  const before = new StudySettings();
  before.buttons = 4;
  before.retry = false;
  before.accents = "ignore";
  before.setCards("flip", 10);
  before.setCards("typed", null);
  const after = new StudySettings();
  expect(after.buttons).toBe(4);
  expect(after.retry).toBe(false);
  expect(after.accents).toBe("ignore");
  expect(after.cards).toEqual({ flip: 10, typed: null, multiple_choice: 20, match: 20, cram: null });
});

test("a_damaged_setting_falls_back_to_its_default", () => {
  localStorage.setItem(SETTINGS_KEY, JSON.stringify({ buttons: 3, retry: "yes", accents: "count", cards: { flip: 50, typed: -1, match: "All", cram: 1e9 } }));
  const settings = new StudySettings();
  expect(settings.buttons).toBe(2);
  expect(settings.retry).toBe(true);
  expect(settings.accents).toBe("count");
  expect(settings.cards).toEqual({ flip: 50, typed: 20, multiple_choice: 20, match: 20, cram: null });
  localStorage.setItem(SETTINGS_KEY, "{not json");
  expect(new StudySettings().buttons).toBe(2);
  localStorage.setItem(SETTINGS_KEY, "[1,2]");
  expect(new StudySettings().cards.typed).toBe(20);
});
