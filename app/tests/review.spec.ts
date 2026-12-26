// SPDX-License-Identifier: AGPL-3.0-or-later
// Review over the made-up library: a card at a time, shown by Space or
// its button, graded by button, key or drag, undone, and closed back into
// the button it grew from.
import { expect, test, type Locator, type Page } from "@playwright/test";
import { openTopic } from "./open-settings";

const BREAKPOINT = 760;

function wide(page: Page): boolean {
  return (page.viewportSize()?.width ?? 0) >= BREAKPOINT;
}

function top(page: Page): Locator {
  return page.locator("[data-page][data-top]");
}

function exactly(name: string): RegExp {
  return new RegExp(`^${name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}$`);
}

const layer = (page: Page) => page.locator("[data-review]");
const card = (page: Page) => layer(page).locator("[data-review-card]");

/** Wait until nothing on screen is moving, so a click lands where it aims. */
async function still(page: Page): Promise<void> {
  await expect.poll(() => page.evaluate(() => document.getAnimations().filter((a) => a.playState === "running").length)).toBe(0);
}

async function openDeck(page: Page, url: string, name: string): Promise<Locator> {
  await page.goto(url);
  await page.locator("[data-page=home] [data-deck]").filter({ has: page.locator("[data-name]", { hasText: exactly(name) }) }).click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText(name);
  await still(page);
  return top(page);
}

/** Open Review due on `name`'s page; the prompt on screen. */
async function review(page: Page, url = "/", name = "Anatomy"): Promise<string> {
  const deck = await openDeck(page, url, name);
  await deck.locator("[data-mode=review]").click();
  await expect(card(page)).toBeVisible();
  await still(page);
  return shown(page);
}

async function shown(page: Page): Promise<string> {
  return (await card(page).getAttribute("data-prompt")) ?? "";
}

async function left(page: Page): Promise<number> {
  const text = (await layer(page).locator("[data-left]").textContent()) ?? "";
  const match = /^(\d+) left$/.exec(text.trim());
  if (!match) throw new Error(`not a count: ${text}`);
  return Number(match[1]);
}

async function reveal(page: Page): Promise<void> {
  await page.keyboard.press("Space");
  await expect(card(page)).toHaveAttribute("data-shown", "");
}

async function chooseInSettings(page: Page, group: string, choice: string): Promise<void> {
  await page.goto("/");
  const buttons = (await openTopic(page, "study-sessions")).getByRole("group", { name: group });
  await buttons.getByRole("button", { name: choice, exact: true }).click();
  await expect(buttons.getByRole("button", { name: choice, exact: true })).toHaveAttribute("aria-pressed", "true");
}

test("cards_per_session_limits_the_pile", async ({ page }) => {
  await chooseInSettings(page, "Review due", "10");
  await page.reload();
  await review(page, "/?library=stacks", "Forty due");
  expect(await left(page)).toBe(10);
});

test("review_opens_from_the_deck_with_the_first_card", async ({ page }) => {
  await review(page);
  await expect(layer(page).getByRole("heading", { level: 1 })).toHaveText("Review");
  await expect(layer(page).locator("[data-review-what]")).toHaveText("Anatomy");
  expect(await left(page)).toBeGreaterThan(0);
  await expect(card(page).locator("[data-front]")).not.toBeEmpty();
  await expect(card(page)).not.toHaveAttribute("data-shown");
  await expect(card(page).locator("[data-answer]")).toBeHidden();
  await expect(layer(page).getByRole("button", { name: /^Show answer/ })).toBeVisible();
  // One deck: the card needn't say which.
  await expect(card(page).locator("[data-card-deck]")).toHaveCount(0);
});

test("space_shows_and_two_grades_good", async ({ page }) => {
  const first = await review(page);
  const before = await left(page);
  await reveal(page);
  await expect(card(page).locator("[data-answer]")).toBeVisible();
  await expect(layer(page).locator("[data-grade]")).toHaveText([/^Again/, /^Good/]);
  await page.keyboard.press("2");
  await expect.poll(() => shown(page)).not.toBe(first);
  expect(await left(page)).toBe(before - 1);
  await expect(card(page)).not.toHaveAttribute("data-shown");
});

test("four_buttons_when_chosen", async ({ page }) => {
  await chooseInSettings(page, "Grading buttons", "Four");
  const first = await review(page);
  const before = await left(page);
  await reveal(page);
  await expect(layer(page).locator("[data-grade]")).toHaveText([/^Again\s*1$/, /^Hard\s*2$/, /^Good\s*3$/, /^Easy\s*4$/]);
  await page.keyboard.press("3");
  await expect.poll(() => shown(page)).not.toBe(first);
  expect(await left(page)).toBe(before - 1);
  // Again keeps the card in the pile.
  await reveal(page);
  await page.keyboard.press("1");
  await expect(card(page)).not.toHaveAttribute("data-shown");
  expect(await left(page)).toBe(before - 1);
});

/** Drag the card `dx` pixels, in steps; `release` lets go. */
async function drag(page: Page, dx: number, release = true): Promise<void> {
  const box = await card(page).boundingBox();
  if (!box) throw new Error("no card");
  const x = box.x + box.width / 2;
  const y = box.y + Math.min(40, box.height / 2);
  await page.mouse.move(x, y);
  await page.mouse.down();
  for (let i = 1; i <= 6; i += 1) {
    await page.mouse.move(x + (dx * i) / 6, y + 2);
  }
  if (release) {
    await page.mouse.up();
  }
}

test("a_drag_past_the_line_grades_and_lights_the_button", async ({ page }) => {
  const first = await review(page);
  const before = await left(page);
  await reveal(page);
  const good = layer(page).locator("[data-grade=good]");
  const hint = layer(page).locator("[data-hint]");
  await drag(page, 40, false);
  await expect(good).not.toHaveAttribute("data-lit");
  await expect(hint).toHaveText("or drag the card left or right");
  const box = await card(page).boundingBox();
  if (!box) throw new Error("no card");
  await page.mouse.move(box.x + box.width / 2 + 90, box.y + 40);
  await expect(good).toHaveAttribute("data-lit", "");
  await expect(hint).toHaveText("Let go for Good");
  await page.mouse.up();
  await expect.poll(() => shown(page)).not.toBe(first);
  expect(await left(page)).toBe(before - 1);
});

test("a_short_drag_springs_back", async ({ page }) => {
  const first = await review(page);
  const before = await left(page);
  // Before the answer shows, no drag grades.
  await drag(page, 160);
  await expect(card(page)).not.toHaveAttribute("data-shown");
  await reveal(page);
  await drag(page, -40);
  await still(page);
  expect(await shown(page)).toBe(first);
  expect(await left(page)).toBe(before);
  await expect(layer(page).locator("[data-grade=again]")).not.toHaveAttribute("data-lit");
});

test("holding_a_key_grades_one_card_each", async ({ page }) => {
  const first = await review(page);
  const before = await left(page);
  await reveal(page);
  for (let i = 0; i < 6; i += 1) {
    await page.keyboard.down("2");
  }
  await page.keyboard.up("2");
  await expect.poll(() => shown(page)).not.toBe(first);
  expect(await left(page)).toBe(before - 1);
  await expect(card(page)).not.toHaveAttribute("data-shown");
  // A key held over the next card doesn't show it either.
  for (let i = 0; i < 4; i += 1) {
    await page.keyboard.down("Space");
  }
  await expect(card(page)).toHaveAttribute("data-shown", "");
  // Still held while a click grades: the next card stays as it is.
  const second = await shown(page);
  await layer(page).locator("[data-grade=good]").click();
  await expect.poll(() => shown(page)).not.toBe(second);
  await page.keyboard.down("Space");
  await page.keyboard.up("Space");
  await expect(card(page)).not.toHaveAttribute("data-shown");
  expect(await left(page)).toBe(before - 2);
  await page.keyboard.up("Space");
  await expect(card(page)).not.toHaveAttribute("data-shown");
  // A "2" held while a click shows the answer doesn't grade it.
  await page.keyboard.down("2");
  await layer(page).locator("[data-show]").click();
  await expect(card(page)).toHaveAttribute("data-shown", "");
  await page.keyboard.down("2");
  await page.keyboard.up("2");
  expect(await left(page)).toBe(before - 2);
  await expect(card(page)).toHaveAttribute("data-shown", "");
});

test("undo_brings_the_card_back", async ({ page }) => {
  const first = await review(page);
  const before = await left(page);
  await reveal(page);
  await page.keyboard.press("2");
  await expect.poll(() => shown(page)).not.toBe(first);
  await page.keyboard.press("ControlOrMeta+z");
  await expect.poll(() => shown(page)).toBe(first);
  expect(await left(page)).toBe(before);
  // And from the session menu.
  await reveal(page);
  await page.keyboard.press("2");
  await expect.poll(() => shown(page)).not.toBe(first);
  await layer(page).getByRole("button", { name: "Session menu" }).click();
  await layer(page).getByRole("menuitem", { name: "Undo" }).click();
  await expect.poll(() => shown(page)).toBe(first);
  expect(await left(page)).toBe(before);
});

test("escape_closes_into_the_button", async ({ page }) => {
  await review(page);
  await page.keyboard.press("Escape");
  await expect(layer(page)).toHaveCount(0);
  await expect(top(page).locator("[data-mode=review]")).toBeFocused();
});

test("review_all_from_home_mixes_decks", async ({ page }) => {
  await page.goto("/");
  await page.locator("[data-review-open]").click();
  await expect(card(page)).toBeVisible();
  await expect(layer(page).locator("[data-review-what]")).toHaveText("Today");
  const decks = new Set<string>();
  for (let i = 0; i < 12 && decks.size < 2; i += 1) {
    const name = (await card(page).locator("[data-card-deck]").textContent()) ?? "";
    expect(name).not.toBe("");
    decks.add(name);
    const now = await shown(page);
    await reveal(page);
    await page.keyboard.press("2");
    await expect.poll(() => shown(page)).not.toBe(now);
  }
  expect(decks.size).toBe(2);
});

test("grade_to_next_card_within_20ms", async ({ page, browserName }) => {
  test.skip(browserName !== "chromium", "timed on Chromium only");
  await page.emulateMedia({ reducedMotion: "reduce" });
  await review(page);
  const times = await page.evaluate(async () => {
    const now = () => document.querySelector("[data-review-card]")?.getAttribute("data-prompt") ?? null;
    const key = (k: string) => (document.activeElement ?? document.body).dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true }));
    const changed = (from: string | null) =>
      new Promise<void>((resolve) => {
        const watch = new MutationObserver(() => {
          if (now() !== from) {
            watch.disconnect();
            resolve();
          }
        });
        watch.observe(document.querySelector("[data-review]") ?? document.body, { subtree: true, attributes: true, childList: true });
      });
    const out: number[] = [];
    for (let i = 0; i < 20; i += 1) {
      key(" ");
      await new Promise((r) => requestAnimationFrame(r));
      const from = now();
      const begun = performance.now();
      const next = changed(from);
      key("2");
      await next;
      out.push(performance.now() - begun);
    }
    return out;
  });
  const sorted = [...times].sort((a, b) => a - b);
  const median = sorted[10] ?? Infinity;
  expect(median).toBeLessThan(20);
});

/** Answer every card left with `key` (after showing each), the first with `first`. */
async function finish(page: Page, key: string, first = key): Promise<void> {
  for (let i = 0; i < 60 && (await card(page).count()) > 0; i += 1) {
    const now = await shown(page);
    await reveal(page);
    await page.keyboard.press(i === 0 ? first : key);
    await expect.poll(async () => ((await card(page).count()) === 0 ? "" : shown(page))).not.toBe(now);
  }
  await expect(layer(page).locator("[data-review-done]")).toBeVisible();
}

/** Ten cards from "One due" (one due, then new ones). */
async function tenFromOneDue(page: Page): Promise<void> {
  await chooseInSettings(page, "Review due", "10");
  await review(page, "/?library=stacks", "One due");
  expect(await left(page)).toBe(10);
}

test("the_done_card_counts_the_session", async ({ page }) => {
  await tenFromOneDue(page);
  await finish(page, "2");
  const done = layer(page).locator("[data-review-done]");
  await expect(done.getByRole("heading", { level: 2 })).toHaveText("Done for now");
  await expect(done).toContainText("10 cards. Sleep does the rest.");
  await expect(done.locator("[data-summary-name]")).toHaveText("One due");
  await expect(done.locator("[data-row=reviewed] b")).toHaveText("10 cards");
  await expect(done.locator("[data-row=time] b")).toHaveText("1 min");
  await expect(layer(page).locator("[data-left]")).toHaveText("");
  await layer(page).getByRole("button", { name: "Back to the deck" }).click();
  await expect(layer(page)).toHaveCount(0);
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("One due");
});

test("mastered_counts_up_from_before", async ({ page }) => {
  await chooseInSettings(page, "Grading buttons", "Four");
  await tenFromOneDue(page);
  // Easy on the due card masters it; Good on the new ones doesn't.
  await finish(page, "3", "4");
  const count = layer(page).locator("[data-row=mastered] [data-count]");
  await expect(count).toHaveAttribute("data-from", "5");
  await expect(count).toHaveText("6");
  await expect(layer(page).locator("[data-row=mastered] b")).toContainText("up 1");
});

test("the_next_review_date_shows", async ({ page }) => {
  await tenFromOneDue(page);
  await finish(page, "2");
  const stamp = layer(page).locator("[data-next] [data-date-stamp]");
  await expect(stamp).toHaveText(/^[A-Z]{3} \d{1,2} [A-Z]{3}$/);
  const expected = await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: { nextDue(scope: unknown, day: { zone: string; now: number }): Promise<{ at: number; localDay: number } | null>; deckNamed(name: string): string } }).kataFake;
    const next = await fake.nextDue({ kind: "deck", deck: fake.deckNamed("One due") }, { zone: Intl.DateTimeFormat().resolvedOptions().timeZone, now: Date.now() });
    return next === null ? "" : String(new Date(next.localDay * 86_400_000).getUTCDate());
  });
  expect((await stamp.textContent())?.split(" ")[1]).toBe(expected);
});

test("home_shows_the_tick_after_a_finished_deck", async ({ page }) => {
  // Finished means nothing is left for today: the session takes it all.
  await review(page, "/?library=stacks", "One due");
  await finish(page, "2");
  await layer(page).getByRole("button", { name: "Back to the deck" }).click();
  await expect(layer(page)).toHaveCount(0);
  await top(page).getByRole("button", { name: /^Back to / }).click();
  const item = page.locator("[data-page=home] [data-deck]").filter({ has: page.locator("[data-name]", { hasText: exactly("One due") }) });
  await expect(item.locator("[data-tick]")).toBeVisible();
  await expect(item).toHaveAccessibleName(/^One due, done today/);
});

test("reduce_motion_the_stamp_is_simply_there", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await tenFromOneDue(page);
  await finish(page, "2");
  const done = layer(page).locator("[data-review-done]");
  await expect(done.locator("[data-done-stamp]")).toBeVisible();
  expect(await done.evaluate((el) => el.getAnimations({ subtree: true }).length)).toBe(0);
  await expect(done.locator("[data-row=mastered] [data-count]")).toHaveText("5");
});

/** From now on, note each text the Done stamp shows while it can be seen, once per change. */
async function noteStamps(page: Page): Promise<() => Promise<string[]>> {
  await page.evaluate(() => {
    const seen: string[] = [];
    (window as unknown as { kataStamps: string[] }).kataStamps = seen;
    const look = () => {
      const stamp = document.querySelector<HTMLElement>("[data-done-stamp]");
      // A stamp kept hidden until its date is known is noted once as "hidden".
      const now = !stamp ? null : getComputedStyle(stamp).visibility === "hidden" ? "hidden" : (stamp.textContent ?? "");
      if (now !== null && seen.at(-1) !== now) {
        seen.push(now);
      }
    };
    new MutationObserver(look).observe(document.body, { subtree: true, childList: true, attributes: true, characterData: true });
  });
  return () => page.evaluate(() => (window as unknown as { kataStamps: string[] }).kataStamps);
}

/** Answer every card left with Good, calling `beforeLast` before the last one. */
async function finishWith(page: Page, beforeLast: () => Promise<void>): Promise<void> {
  for (let i = 0; i < 60 && (await card(page).count()) > 0; i += 1) {
    const now = await shown(page);
    if ((await left(page)) === 1) {
      await beforeLast();
    }
    await reveal(page);
    await page.keyboard.press("2");
    await expect.poll(async () => ((await card(page).count()) === 0 ? "" : shown(page))).not.toBe(now);
  }
  await expect(layer(page).locator("[data-review-done]")).toBeVisible();
}

test("the_done_stamp_shows_its_date_from_the_start_and_never_changes", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await tenFromOneDue(page);
  const stamps = await noteStamps(page);
  await finish(page, "2");
  // The next review is read once the session's own finish has been read.
  await expect(layer(page).locator("[data-next]")).toBeVisible();
  expect(await stamps()).toEqual([expect.stringMatching(/^DONE \d{1,2} [A-Z]{3}$/)]);
});

test("a_session_finished_past_midnight_stamps_the_new_day_once_known_and_never_changes", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  // The library reads 7 December; the end of its day is minutes off, so it hasn't read again by the finish.
  await page.clock.install({ time: new Date(2026, 11, 7, 23, 57, 0) });
  await tenFromOneDue(page);
  const stamps = await noteStamps(page);
  await finishWith(page, () => page.clock.setSystemTime(new Date(2026, 11, 8, 0, 0, 30)));
  await expect(layer(page).locator("[data-next]")).toBeVisible();
  expect(await stamps()).toEqual(["hidden", "DONE 8 DEC"]);
});

test("a_session_finished_after_a_flight_across_the_date_line_stamps_the_sessions_own_date", async ({ page }) => {
  await page.addInitScript(() => {
    // The device's zone, which the test moves as a flight would.
    const resolved = Intl.DateTimeFormat.prototype.resolvedOptions;
    const w = window as unknown as { kataZone: string };
    w.kataZone = "Pacific/Kiritimati";
    Intl.DateTimeFormat.prototype.resolvedOptions = function (this: Intl.DateTimeFormat) {
      return { ...resolved.call(this), timeZone: w.kataZone };
    };
  });
  await page.emulateMedia({ reducedMotion: "reduce" });
  // 15:30 on 7 December at Kiritimati is 14:30 on 6 December at Pago Pago.
  await page.clock.install({ time: new Date(Date.UTC(2026, 11, 7, 1, 30)) });
  await tenFromOneDue(page);
  const stamps = await noteStamps(page);
  // Landed before the library reads again: its date is still Kiritimati's.
  await finishWith(page, () =>
    page.evaluate(() => {
      (window as unknown as { kataZone: string }).kataZone = "Pacific/Pago_Pago";
    }),
  );
  await expect(layer(page).locator("[data-next]")).toBeVisible();
  expect(await stamps()).toEqual(["hidden", "DONE 6 DEC"]);
});

test("a_day_turning_mid_session_keeps_the_session", async ({ page }) => {
  await page.clock.install({ time: new Date(2026, 11, 7, 23, 59, 0) });
  const first = await review(page, "/?library=stacks", "Five due");
  const before = await left(page);
  await reveal(page);
  await page.keyboard.press("2");
  await expect.poll(() => shown(page)).not.toBe(first);
  await page.clock.fastForward("02:00");
  // Past midnight: the library is read again for the new day; the session goes on.
  await expect(layer(page)).toBeVisible();
  expect(await left(page)).toBe(before - 1);
  const second = await shown(page);
  await reveal(page);
  await page.keyboard.press("2");
  await expect.poll(() => shown(page)).not.toBe(second);
  expect(await left(page)).toBe(before - 2);
});

test("key_hints_show_only_on_wide_screens", async ({ page }) => {
  await review(page);
  const hint = layer(page).locator("[data-show] kbd");
  await expect(hint).toBeVisible({ visible: wide(page) });
  await reveal(page);
  await expect(layer(page).locator("[data-grade] kbd").first()).toBeVisible({ visible: wide(page) });
});

test("a_deck_of_new_cards_can_be_reviewed", async ({ page }) => {
  await page.goto("/?library=empty");
  await page.waitForFunction(() => "kataFake" in window);
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: { createDeck(n: string, c: null): Promise<string>; addCard(d: string, k: string, f: string, b: string): string } }).kataFake;
    const id = await fake.createDeck("Fresh", null);
    for (let i = 0; i < 25; i += 1) {
      fake.addCard(id, "basic", `Question ${String(i + 1)}`, `Answer ${String(i + 1)}`);
    }
    window.dispatchEvent(new Event("focus"));
  });
  // Home: 20 new cards are ready today, not "Nothing due".
  const ready = page.locator("[data-ready]");
  await expect(ready.locator("[data-ready-day]")).toHaveAttribute("data-cards", "20");
  await expect(ready.locator("[data-key=new] b")).toHaveText("20");
  await page.locator("[data-page=home] [data-deck]").filter({ has: page.locator("[data-name]", { hasText: exactly("Fresh") }) }).click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("Fresh");
  await still(page);
  const row = top(page).locator("[data-mode=review]");
  await expect(row).toContainText("20 new cards");
  await row.click();
  await expect(card(page)).toBeVisible();
  expect(await left(page)).toBe(20);
});

test("a_cloze_card_hides_the_cloze_it_asks", async ({ page }) => {
  await page.goto("/?library=empty");
  await page.waitForFunction(() => "kataFake" in window);
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: { createDeck(n: string, c: null): Promise<string>; addCard(d: string, k: string, f: string, b: string): string } }).kataFake;
    const id = await fake.createDeck("Capitals", null);
    fake.addCard(id, "cloze", "{{c1::Canberra::city}} is on the {{c2::Molonglo}}", "");
    window.dispatchEvent(new Event("focus"));
  });
  await page.locator("[data-page=home] [data-deck]").filter({ has: page.locator("[data-name]", { hasText: exactly("Capitals") }) }).click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("Capitals");
  await still(page);
  await top(page).locator("[data-mode=review]").click();
  const front = card(page).locator("[data-front]");
  await expect(front).toBeVisible();
  // Cloze 1 is asked first: its answer is a blank with the hint; cloze 2 reads plainly.
  await expect(front).toHaveText("[city] is on the Molonglo");
  await reveal(page);
  await expect(front.locator(".kata-cloze-shown")).toHaveText("Canberra");
});

test("closing_with_unsaved_answers_asks_first", async ({ page }) => {
  const first = await review(page);
  await page.evaluate(() => {
    (window as unknown as { kataFake: { failWrites(fail: boolean): void } }).kataFake.failWrites(true);
  });
  await reveal(page);
  await page.keyboard.press("2");
  await expect.poll(() => shown(page)).not.toBe(first);
  await expect(layer(page).locator("[data-saving-failed]")).toBeVisible();
  // Escape doesn't throw the answer away: it asks.
  await page.keyboard.press("Escape");
  const ask = layer(page).locator("[data-unsaved]");
  await expect(ask).toBeVisible();
  await expect(ask).toContainText("isn't saved");
  await expect(layer(page)).toBeVisible();
  // Try again saves it, then closes.
  await page.evaluate(() => {
    (window as unknown as { kataFake: { failWrites(fail: boolean): void } }).kataFake.failWrites(false);
  });
  await ask.getByRole("button", { name: "Try again" }).click();
  await expect(layer(page)).toHaveCount(0);
  expect(await page.evaluate(() => (window as unknown as { kataFake: { answers(): unknown[] } }).kataFake.answers().length)).toBe(1);
});

test("close_anyway_leaves_the_unsaved_answer", async ({ page }) => {
  const first = await review(page);
  await page.evaluate(() => {
    (window as unknown as { kataFake: { failWrites(fail: boolean): void } }).kataFake.failWrites(true);
  });
  await reveal(page);
  await page.keyboard.press("2");
  await expect.poll(() => shown(page)).not.toBe(first);
  // The Close button asks too.
  await layer(page).locator("[data-review-close]").click();
  await layer(page).locator("[data-unsaved]").getByRole("button", { name: "Close anyway" }).click();
  await expect(layer(page)).toHaveCount(0);
  expect(await page.evaluate(() => (window as unknown as { kataFake: { answers(): unknown[] } }).kataFake.answers().length)).toBe(0);
});

test("a_next_page_that_cant_be_read_offers_try_again", async ({ page }) => {
  await chooseInSettings(page, "Review due", "All");
  await review(page, "/?library=stacks", "Forty due");
  const before = await left(page);
  await page.evaluate(() => {
    (window as unknown as { kataFake: { failReads(fail: boolean): void } }).kataFake.failReads(true);
  });
  // Answer the first page (twenty), past where the next is read.
  for (let i = 0; i < 25 && (await card(page).count()) > 0; i += 1) {
    const now = await shown(page);
    await reveal(page);
    await page.keyboard.press("2");
    await expect.poll(async () => ((await card(page).count()) === 0 ? "" : shown(page))).not.toBe(now);
  }
  const note = layer(page).locator("[data-read-failed]");
  await expect(note).toBeVisible();
  await page.evaluate(() => {
    (window as unknown as { kataFake: { failReads(fail: boolean): void } }).kataFake.failReads(false);
  });
  await note.getByRole("button", { name: "Try again" }).click();
  await expect(card(page)).toBeVisible();
  expect(await left(page)).toBe(before - 20);
});

test("the_card_is_named_by_what_it_says", async ({ page }) => {
  await review(page);
  const front = ((await card(page).locator("[data-front]").innerText()) ?? "").replace(/\s+/g, " ").trim();
  await expect(card(page)).toHaveAccessibleName(front);
  await reveal(page);
  await still(page);
  const answer = ((await card(page).locator("[data-answer]").innerText()) ?? "").replace(/\s+/g, " ").trim();
  await expect(card(page)).toHaveAccessibleName(`${front} ${answer}`);
});

test("a_click_inside_the_card_still_works", async ({ page }) => {
  await review(page);
  await reveal(page);
  await still(page);
  // A toggle in the card's own content, as a card's Markdown can hold.
  await card(page)
    .locator("[data-answer]")
    .evaluate((answer) => {
      const more = document.createElement("details");
      more.innerHTML = "<summary>More</summary><p>Hidden detail</p>";
      answer.append(more);
    });
  const before = await left(page);
  await card(page).locator("summary").click();
  await expect(card(page).locator("details")).toHaveAttribute("open", "");
  expect(await left(page)).toBe(before);
});

test("a_flick_off_the_card_never_leaves_it_held", async ({ page }) => {
  await review(page);
  await reveal(page);
  await still(page);
  const box = await card(page).boundingBox();
  if (!box) throw new Error("no card");
  // Pressed just inside the edge, then off the card in one move, and let go there.
  const x = box.x + box.width - 3;
  const y = box.y + 40;
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + 60, y);
  await page.mouse.up();
  await expect(card(page)).not.toHaveClass(/lifted/);
  // With no button held, the card no longer follows the mouse.
  await page.mouse.move(x + 200, y);
  await expect(card(page)).not.toHaveAttribute("data-side", /./);
});

test("closing_while_an_answer_saves_waits_for_it", async ({ page }) => {
  const writes = (ms: number, fail: boolean) =>
    page.evaluate(
      ([wait, failing]) => {
        const fake = (window as unknown as { kataFake: { failWrites(fail: boolean): void; slowWrites(ms: number): void } }).kataFake;
        fake.slowWrites(wait);
        fake.failWrites(failing);
      },
      [ms, fail] as const,
    );
  const first = await review(page);
  // An answer still being written when Escape comes, which then fails.
  await writes(1_500, true);
  await reveal(page);
  await page.keyboard.press("2");
  await expect.poll(() => shown(page)).not.toBe(first);
  await page.keyboard.press("Escape");
  await expect(layer(page).locator("[data-unsaved]")).toBeVisible();
  await expect(layer(page)).toBeVisible();
  // One that saves in the end: review closes once it is written.
  await writes(1_500, false);
  await layer(page).locator("[data-unsaved]").getByRole("button", { name: "Try again" }).click();
  await expect(layer(page)).toHaveCount(0);
  expect(await page.evaluate(() => (window as unknown as { kataFake: { answers(): unknown[] } }).kataFake.answers().length)).toBe(1);
});

test("only_the_pointer_that_pressed_the_card_moves_it", async ({ page }) => {
  await review(page);
  await reveal(page);
  await still(page);
  const before = await left(page);
  const shownBefore = await shown(page);
  // One finger rests on the card; another lands and lifts far to the side.
  await card(page).evaluate((el) => {
    const box = el.getBoundingClientRect();
    const at = (id: number, x: number) => ({ pointerId: id, clientX: x, clientY: box.top + 40, bubbles: true, isPrimary: id === 1 });
    el.dispatchEvent(new PointerEvent("pointerdown", at(1, box.left + box.width / 2)));
    window.dispatchEvent(new PointerEvent("pointermove", at(2, box.right + 300)));
    window.dispatchEvent(new PointerEvent("pointerup", at(2, box.right + 300)));
  });
  expect(await left(page)).toBe(before);
  expect(await shown(page)).toBe(shownBefore);
  await expect(card(page)).not.toHaveAttribute("data-side", /./);
  // The finger that pressed lets go where it pressed: the card springs home.
  await card(page).evaluate((el) => {
    const box = el.getBoundingClientRect();
    window.dispatchEvent(new PointerEvent("pointerup", { pointerId: 1, clientX: box.left + box.width / 2, clientY: box.top + 40, bubbles: true }));
  });
  await expect(card(page)).not.toHaveClass(/lifted/);
});

test("closing_while_saving_says_so_and_can_close_anyway", async ({ page }) => {
  const slow = (ms: number) =>
    page.evaluate((wait) => {
      (window as unknown as { kataFake: { slowWrites(ms: number): void } }).kataFake.slowWrites(wait);
    }, ms);
  const first = await review(page);
  await slow(1_500);
  await reveal(page);
  await page.keyboard.press("2");
  await expect.poll(() => shown(page)).not.toBe(first);
  const note = layer(page).locator("[data-closing]");
  // Count how often review shrinks away: once, however often Close is pressed.
  await page.evaluate(() => {
    const animate = Element.prototype.animate;
    const counted = window as unknown as { shrinks: number };
    counted.shrinks = 0;
    Element.prototype.animate = function (this: Element, ...args: Parameters<Element["animate"]>) {
      if (this.matches("[data-review]")) {
        counted.shrinks += 1;
      }
      return animate.apply(this, args);
    };
  });
  await reveal(page);
  await page.keyboard.press("Escape");
  await expect(note).toContainText("Saving your last answer");
  // A second press, or a grade key, changes nothing while it waits.
  const now = await shown(page);
  await page.keyboard.press("Escape");
  await page.keyboard.press("2");
  expect(await shown(page)).toBe(now);
  await expect(note).toBeVisible();
  // Once written, review closes by itself, once.
  await expect(layer(page)).toHaveCount(0);
  expect(await page.evaluate(() => (window as unknown as { shrinks: number }).shrinks)).toBe(1);
  expect(await page.evaluate(() => (window as unknown as { kataFake: { answers(): unknown[] } }).kataFake.answers().length)).toBe(1);
  // A write that never ends never traps review.
  const again = await review(page);
  await slow(600_000);
  await reveal(page);
  await page.keyboard.press("2");
  await expect.poll(() => shown(page)).not.toBe(again);
  await page.keyboard.press("Escape");
  await note.getByRole("button", { name: "Close anyway" }).click();
  await expect(layer(page)).toHaveCount(0);
});

test("close_anyway_works_from_the_keyboard", async ({ page }) => {
  const first = await review(page);
  await page.evaluate(() => {
    (window as unknown as { kataFake: { slowWrites(ms: number): void } }).kataFake.slowWrites(600_000);
  });
  await reveal(page);
  await page.keyboard.press("2");
  await expect.poll(() => shown(page)).not.toBe(first);
  await page.keyboard.press("Escape");
  const anyway = layer(page).locator("[data-closing]").getByRole("button", { name: "Close anyway" });
  await expect(anyway).toBeVisible();
  for (let i = 0; i < 12 && !(await anyway.evaluate((el) => el === document.activeElement)); i += 1) {
    await page.keyboard.press("Tab");
  }
  await expect(anyway).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(layer(page)).toHaveCount(0);
});

const fake = (page: Page) => ({
  failWrites: (fail: boolean) =>
    page.evaluate((f) => {
      (window as unknown as { kataFake: { failWrites(fail: boolean): void } }).kataFake.failWrites(f);
    }, fail),
  slowWrites: (ms: number) =>
    page.evaluate((m) => {
      (window as unknown as { kataFake: { slowWrites(ms: number): void } }).kataFake.slowWrites(m);
    }, ms),
  answers: () => page.evaluate(() => (window as unknown as { kataFake: { answers(): unknown[] } }).kataFake.answers().length),
});

/** Show the answer and grade Good with the mouse, so focus stays where it was. */
async function goodByMouse(page: Page): Promise<void> {
  const now = await shown(page);
  await layer(page).locator("[data-show]").click();
  await layer(page).getByRole("button", { name: /^Good/ }).click();
  await expect.poll(async () => ((await card(page).count()) === 0 ? "" : shown(page))).not.toBe(now);
}

test("undo_from_the_done_card_reads_the_date_again", async ({ page }) => {
  await page.goto("/?library=empty");
  await page.waitForFunction(() => "kataFake" in window);
  await page.evaluate(async () => {
    const made = (window as unknown as { kataFake: { createDeck(n: string, c: null): Promise<string>; addCard(d: string, k: string, f: string, b: string): string } }).kataFake;
    made.addCard(await made.createDeck("Single", null), "basic", "Alone", "Yes");
    window.dispatchEvent(new Event("focus"));
  });
  await page.locator("[data-page=home] [data-deck]").filter({ has: page.locator("[data-name]", { hasText: /^Single$/ }) }).click();
  await top(page).locator("[data-mode=review]").click();
  await expect(card(page)).toBeVisible();
  await still(page);
  const stamp = layer(page).locator("[data-next] [data-date-stamp]");
  const expected = () =>
    page.evaluate(async () => {
      const made = (window as unknown as { kataFake: { nextDue(scope: unknown, day: { zone: string; now: number }): Promise<{ at: number; localDay: number } | null>; deckNamed(name: string): string } }).kataFake;
      const next = await made.nextDue({ kind: "deck", deck: made.deckNamed("Single") }, { zone: Intl.DateTimeFormat().resolvedOptions().timeZone, now: Date.now() });
      return next === null ? "" : String(new Date(next.localDay * 86_400_000).getUTCDate());
    });
  await reveal(page);
  await page.keyboard.press("2");
  await expect(stamp).toBeVisible();
  const first = (await stamp.textContent())?.split(" ")[1];
  expect(first).toBe(await expected());
  // Undone and answered again, later: the date is read again, not kept.
  await layer(page).getByRole("button", { name: "Session menu" }).click();
  await page.getByRole("menuitem", { name: "Undo" }).click();
  await expect(card(page)).toBeVisible();
  await reveal(page);
  await page.keyboard.press("1");
  await reveal(page);
  await page.keyboard.press("2");
  await expect(stamp).toBeVisible();
  const again = await expected();
  expect(again).not.toBe(first);
  await expect.poll(async () => (await stamp.textContent())?.split(" ")[1]).toBe(again);
});

test("a_later_save_puts_the_closing_question_away", async ({ page }) => {
  await review(page);
  await fake(page).failWrites(true);
  await goodByMouse(page);
  await page.keyboard.press("Escape");
  const ask = layer(page).locator("[data-unsaved]");
  await expect(ask).toBeVisible();
  // Not closed after all: answering on saves everything once writes work again.
  await fake(page).failWrites(false);
  await goodByMouse(page);
  await expect(layer(page).locator("[data-saving-failed]")).toHaveCount(0);
  await expect(ask).toHaveCount(0);
  // A later failure only says so: nobody asked to close this time.
  await fake(page).failWrites(true);
  await goodByMouse(page);
  await expect(layer(page).locator("[data-saving-failed]")).toBeVisible();
  await expect(ask).toHaveCount(0);
});

test("try_again_that_fails_keeps_focus_on_it", async ({ page }) => {
  await review(page);
  await fake(page).failWrites(true);
  await goodByMouse(page);
  await page.keyboard.press("Escape");
  const again = layer(page).locator("[data-unsaved]").getByRole("button", { name: "Try again" });
  await expect(again).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(again).toBeVisible();
  await expect(again).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(again).toBeFocused();
  expect(await fake(page).answers()).toBe(0);
});

test("try_again_after_a_failed_read_keeps_focus_in_review", async ({ page }) => {
  await chooseInSettings(page, "Review due", "All");
  await review(page, "/?library=stacks", "Forty due");
  await page.evaluate(() => {
    (window as unknown as { kataFake: { failReads(fail: boolean): void } }).kataFake.failReads(true);
  });
  for (let i = 0; i < 25 && (await card(page).count()) > 0; i += 1) {
    const now = await shown(page);
    await reveal(page);
    await page.keyboard.press("2");
    await expect.poll(async () => ((await card(page).count()) === 0 ? "" : shown(page))).not.toBe(now);
  }
  const retry = layer(page).locator("[data-read-failed]").getByRole("button", { name: "Try again" });
  await retry.focus();
  await page.evaluate(() => {
    (window as unknown as { kataFake: { failReads(fail: boolean): void } }).kataFake.failReads(false);
  });
  await page.keyboard.press("Enter");
  await expect(card(page)).toBeVisible();
  await expect(layer(page).locator("[data-show]")).toBeFocused();
});

test("the_saving_notes_are_said_where_they_will_be_heard", async ({ page }) => {
  const first = await review(page);
  // The live region is there before anything is said in it.
  const status = layer(page).locator("[data-review-status]");
  await expect(status).toHaveAttribute("role", "status");
  await expect(status).toHaveText("");
  await fake(page).slowWrites(600_000);
  await reveal(page);
  await page.keyboard.press("2");
  await expect.poll(() => shown(page)).not.toBe(first);
  await page.keyboard.press("Escape");
  // Only words in the live region: its buttons sit beside it, not read out with it.
  await expect(status).toHaveText("Saving your last answer, then closing.");
  await expect(status.getByRole("button")).toHaveCount(0);
  await expect(layer(page).locator("[data-closing]").getByRole("button", { name: "Close anyway" })).toBeVisible();
});

test("a_failed_save_is_said_without_its_button", async ({ page }) => {
  await review(page);
  await fake(page).failWrites(true);
  await goodByMouse(page);
  const status = layer(page).locator("[data-review-status]");
  await expect(status).toHaveText("Your last answer isn't saved yet.");
  await expect(status.getByRole("button")).toHaveCount(0);
  await expect(layer(page).locator("[data-saving-failed]").getByRole("button", { name: "Try again" })).toBeVisible();
});

test("a_drag_held_when_closing_waits_never_grades", async ({ page }) => {
  const first = await review(page);
  await fake(page).slowWrites(1_500);
  await reveal(page);
  await page.keyboard.press("2");
  await expect.poll(() => shown(page)).not.toBe(first);
  await reveal(page);
  await still(page);
  // Held past the line, then Escape, then let go there.
  await card(page).evaluate((el) => {
    const box = el.getBoundingClientRect();
    const at = (x: number) => ({ pointerId: 1, pointerType: "mouse", buttons: 1, clientX: x, clientY: box.top + 40, bubbles: true });
    el.dispatchEvent(new PointerEvent("pointerdown", at(box.left + box.width / 2)));
    window.dispatchEvent(new PointerEvent("pointermove", at(box.right + 300)));
  });
  await page.keyboard.press("Escape");
  await expect(layer(page).locator("[data-closing]")).toBeVisible();
  await page.evaluate(() => {
    window.dispatchEvent(new PointerEvent("pointerup", { pointerId: 1, pointerType: "mouse", clientX: 2_000, clientY: 200, bubbles: true }));
  });
  await expect(layer(page)).toHaveCount(0);
  expect(await fake(page).answers()).toBe(1);
});

/** Send pointer `steps` to the card, each `at` a share of its width from its left edge. */
async function press(page: Page, steps: { type: string; id: number; kind: string; at: number; buttons: number }[]): Promise<void> {
  await card(page).evaluate((el, all) => {
    const box = el.getBoundingClientRect();
    for (const s of all) {
      const init = { pointerId: s.id, pointerType: s.kind, buttons: s.buttons, clientX: box.left + box.width * s.at, clientY: box.top + 40, bubbles: true };
      const target = s.type === "pointerdown" ? el : window;
      target.dispatchEvent(new PointerEvent(s.type, init));
    }
  }, steps);
}

test("a_press_after_a_release_went_unseen_starts_afresh", async ({ page }) => {
  await review(page);
  await reveal(page);
  await still(page);
  const before = await left(page);
  const now = await shown(page);
  // Pressed at the left and moved; the release is never seen. Then a tap at the right.
  await press(page, [
    { type: "pointerdown", id: 1, kind: "mouse", at: 0.1, buttons: 1 },
    { type: "pointermove", id: 1, kind: "mouse", at: 0.3, buttons: 1 },
    { type: "pointerdown", id: 1, kind: "mouse", at: 0.9, buttons: 1 },
    { type: "pointermove", id: 1, kind: "mouse", at: 0.9, buttons: 1 },
    { type: "pointerup", id: 1, kind: "mouse", at: 0.9, buttons: 0 },
  ]);
  expect(await left(page)).toBe(before);
  expect(await shown(page)).toBe(now);
  await expect(card(page)).not.toHaveClass(/lifted/);
});

test("a_pen_lifted_unseen_lets_go_of_the_card", async ({ page }) => {
  await review(page);
  await reveal(page);
  await still(page);
  const before = await left(page);
  await press(page, [
    { type: "pointerdown", id: 7, kind: "pen", at: 0.5, buttons: 1 },
    { type: "pointermove", id: 7, kind: "pen", at: 1.6, buttons: 1 },
    // Hovering, its tip up: the release went unseen.
    { type: "pointermove", id: 7, kind: "pen", at: 1.6, buttons: 0 },
  ]);
  await expect(card(page)).not.toHaveClass(/lifted/);
  await expect(card(page)).not.toHaveAttribute("data-side", /./);
  expect(await left(page)).toBe(before);
});

test("a_cancelled_drag_never_grades", async ({ page }) => {
  await review(page);
  await reveal(page);
  await still(page);
  const before = await left(page);
  const now = await shown(page);
  await press(page, [
    { type: "pointerdown", id: 3, kind: "touch", at: 0.5, buttons: 1 },
    { type: "pointermove", id: 3, kind: "touch", at: 1.6, buttons: 1 },
    { type: "pointercancel", id: 3, kind: "touch", at: 1.6, buttons: 0 },
  ]);
  expect(await left(page)).toBe(before);
  expect(await shown(page)).toBe(now);
  await expect(card(page)).not.toHaveClass(/lifted/);
});

test("the_typed_toggles_wait_while_closing_waits", async ({ page }) => {
  await page.goto("/?library=empty");
  await page.waitForFunction(() => "kataFake" in window);
  await page.evaluate(async () => {
    const made = (window as unknown as { kataFake: { createDeck(n: string, c: null): Promise<string>; addCard(d: string, k: string, f: string, b: string): string } }).kataFake;
    const deck = await made.createDeck("Words", null);
    made.addCard(deck, "basic", "One", "uno");
    made.addCard(deck, "basic", "Two", "dos");
    window.dispatchEvent(new Event("focus"));
  });
  await page.locator("[data-page=home] [data-deck]").filter({ has: page.locator("[data-name]", { hasText: /^Words$/ }) }).click();
  await top(page).locator("[data-mode=typed]").click();
  const answer = layer(page).getByRole("textbox", { name: "Your answer" });
  await expect(answer).toBeVisible();
  await fake(page).slowWrites(600_000);
  await answer.fill("x");
  await answer.press("Enter");
  const giveUp = layer(page).locator("[data-giveup]");
  const go = layer(page).locator("[data-continue]");
  await expect(giveUp.or(go)).toBeVisible();
  if ((await giveUp.count()) > 0) {
    await giveUp.click();
  }
  await go.click();
  await page.keyboard.press("Escape");
  await expect(layer(page).locator("[data-closing]")).toBeVisible();
  await layer(page).getByRole("button", { name: "Session menu" }).click();
  await expect(page.getByRole("menuitemcheckbox", { name: "Accents count" })).toBeDisabled();
  await expect(page.getByRole("menuitemcheckbox", { name: "Retry a wrong typed answer" })).toBeDisabled();
});

test("try_again_that_fails_again_says_so", async ({ page }) => {
  await review(page);
  await fake(page).failWrites(true);
  await goodByMouse(page);
  await page.keyboard.press("Escape");
  const ask = layer(page).locator("[data-unsaved]");
  await expect(ask).toBeVisible();
  // Count what a screen reader hears change in the alert.
  await ask.evaluate((el) => {
    const counted = window as unknown as { changes: number };
    counted.changes = 0;
    new MutationObserver((records) => {
      counted.changes += records.length;
    }).observe(el, { childList: true, characterData: true, subtree: true });
  });
  for (let i = 0; i < 2; i += 1) {
    const before = await page.evaluate(() => (window as unknown as { changes: number }).changes);
    await ask.getByRole("button", { name: "Try again" }).click();
    await expect.poll(() => page.evaluate(() => (window as unknown as { changes: number }).changes)).toBeGreaterThan(before);
    await expect(ask).toContainText("Still not saved.");
  }
});

test("try_again_on_a_read_that_fails_again_keeps_focus_on_it", async ({ page }) => {
  await chooseInSettings(page, "Review due", "All");
  await review(page, "/?library=stacks", "Forty due");
  await page.evaluate(() => {
    (window as unknown as { kataFake: { failReads(fail: boolean): void } }).kataFake.failReads(true);
  });
  for (let i = 0; i < 25 && (await card(page).count()) > 0; i += 1) {
    const now = await shown(page);
    await reveal(page);
    await page.keyboard.press("2");
    await expect.poll(async () => ((await card(page).count()) === 0 ? "" : shown(page))).not.toBe(now);
  }
  const retry = layer(page).locator("[data-read-failed]").getByRole("button", { name: "Try again" });
  await retry.focus();
  await page.keyboard.press("Enter");
  await expect(retry).toBeVisible();
  await expect(retry).toBeFocused();
});

test("waiting_for_the_next_page_says_so", async ({ page }) => {
  await chooseInSettings(page, "Review due", "All");
  await review(page, "/?library=stacks", "Forty due");
  await page.evaluate(() => {
    (window as unknown as { kataFake: { slowStudies(ms: number): void } }).kataFake.slowStudies(3_000);
  });
  // Answer faster than the next page comes (as Skip on the last card read does too).
  for (let i = 0; i < 25 && (await card(page).count()) > 0; i += 1) {
    const now = await shown(page);
    await reveal(page);
    await page.keyboard.press("2");
    await expect.poll(async () => ((await card(page).count()) === 0 ? "" : shown(page))).not.toBe(now);
  }
  const note = layer(page).locator("[data-reading]");
  await expect(note).toBeVisible();
  await expect(note).toHaveAttribute("role", "status");
  await expect(card(page)).toBeVisible({ timeout: 10_000 });
  await expect(note).toHaveCount(0);
});

test("a_drag_held_when_closing_waits_springs_home_at_once", async ({ page }) => {
  const first = await review(page);
  await fake(page).slowWrites(3_000);
  await reveal(page);
  await page.keyboard.press("2");
  await expect.poll(() => shown(page)).not.toBe(first);
  await reveal(page);
  await still(page);
  await press(page, [
    { type: "pointerdown", id: 1, kind: "mouse", at: 0.5, buttons: 1 },
    { type: "pointermove", id: 1, kind: "mouse", at: 1.6, buttons: 1 },
  ]);
  await expect(card(page)).toHaveAttribute("data-side", "good");
  await page.keyboard.press("Escape");
  await expect(layer(page).locator("[data-closing]")).toBeVisible();
  // Still held and moved: it no longer promises a grade.
  await press(page, [{ type: "pointermove", id: 1, kind: "mouse", at: 1.7, buttons: 1 }]);
  await expect(card(page)).not.toHaveAttribute("data-side", "good");
  await expect(card(page)).not.toHaveClass(/lifted/);
});

test("a_second_try_again_says_nothing_until_it_fails", async ({ page }) => {
  await review(page);
  await fake(page).failWrites(true);
  await goodByMouse(page);
  await page.keyboard.press("Escape");
  const ask = layer(page).locator("[data-unsaved]");
  await ask.getByRole("button", { name: "Try again" }).click();
  await expect(ask).toContainText("Still not saved.");
  // The next try is still saving: the last failure is no longer news.
  await fake(page).slowWrites(3_000);
  await ask.getByRole("button", { name: "Try again" }).click();
  await expect(ask).not.toContainText("Still not saved.");
  await expect(ask).toContainText("Still not saved.", { timeout: 6_000 });
});

test("edit_this_card_changes_the_card_on_screen", async ({ page }) => {
  await page.goto("/?library=empty");
  await page.waitForFunction(() => "kataFake" in window);
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: { createDeck(n: string, c: null): Promise<string>; addCard(d: string, k: string, f: string, b: string): string } }).kataFake;
    const id = await fake.createDeck("Capitals", null);
    fake.addCard(id, "basic", "Capital of Australia?", "Canberra");
    fake.addCard(id, "basic", "Capital of Peru?", "Lima");
    window.dispatchEvent(new Event("focus"));
  });
  await page.locator("[data-page=home] [data-deck]").filter({ has: page.locator("[data-name]", { hasText: exactly("Capitals") }) }).click();
  await still(page);
  await top(page).locator("[data-mode=review]").click();
  const front = card(page).locator("[data-front]");
  await expect(front).toHaveText("Capital of Australia?");
  // Review slides in: a click while it moves can land beside its target.
  await still(page);
  await layer(page).getByRole("button", { name: "Session menu" }).click();
  await page.getByRole("menuitem", { name: "Edit this card" }).click();
  const editor = layer(page).locator("[data-review-editor]");
  await expect(editor.getByRole("heading", { name: "Edit card" })).toBeVisible();
  const field = editor.locator("[data-field=front] .cm-content");
  await field.click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.press("Backspace");
  await page.keyboard.type(" (the city)?");
  // Keys typed in the editor grade nothing.
  await page.keyboard.type(" 1 2");
  await editor.getByRole("button", { name: "Done" }).click();
  await expect(editor).toHaveCount(0);
  await expect(front).toHaveText("Capital of Australia (the city)? 1 2");
  expect(await left(page)).toBe(2);
  // Escape closes the editor, not review.
  await layer(page).getByRole("button", { name: "Session menu" }).click();
  await page.getByRole("menuitem", { name: "Edit this card" }).click();
  await expect(editor).toBeVisible();
  await editor.locator("[data-field=front] .cm-content").click();
  // The field takes the first Escape (it leaves the field); the next is Done.
  await page.keyboard.press("Escape");
  await expect(editor).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(editor).toHaveCount(0);
  await expect(card(page)).toBeVisible();
});

test("done_with_a_change_elsewhere_unresolved_asks_first", async ({ page }) => {
  await page.goto("/?library=empty");
  await page.waitForFunction(() => "kataFake" in window);
  const id = await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: { createDeck(n: string, c: null): Promise<string>; addCard(d: string, k: string, f: string, b: string): string } }).kataFake;
    const deck = await fake.createDeck("Capitals", null);
    const id = fake.addCard(deck, "basic", "Capital of Australia?", "Canberra");
    window.dispatchEvent(new Event("focus"));
    return id;
  });
  await page.locator("[data-page=home] [data-deck]").filter({ has: page.locator("[data-name]", { hasText: exactly("Capitals") }) }).click();
  await still(page);
  await top(page).locator("[data-mode=review]").click();
  await expect(card(page)).toBeVisible();
  await still(page);
  await layer(page).getByRole("button", { name: "Session menu" }).click();
  await page.getByRole("menuitem", { name: "Edit this card" }).click();
  const editor = layer(page).locator("[data-review-editor]");
  await expect(editor).toBeVisible();
  await page.evaluate((id) => (window as unknown as { kataFake: { editBack(id: string, back: string): void } }).kataFake.editBack(id, "Canberra, said elsewhere"), id);
  await editor.locator("[data-field=back] .cm-content").click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.type(" (mine)");
  await expect(editor.locator("[data-changed-elsewhere]")).toBeVisible();
  await editor.getByRole("button", { name: "Done" }).click();
  const held = editor.locator("[data-leave-held]");
  await expect(held).toContainText("isn't saved");
  await expect(editor.locator("[data-field=back] .cm-content")).toHaveText("Canberra (mine)");
  await held.getByRole("button", { name: "Leave without saving" }).click();
  await expect(editor).toHaveCount(0);
  await expect(card(page)).toBeVisible();
});

test("leaving_without_saving_closes_a_review_s_editor_whatever_asked_last", async ({ page }) => {
  await page.goto("/?library=empty");
  await page.waitForFunction(() => "kataFake" in window);
  const id = await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: { createDeck(n: string, c: null): Promise<string>; addCard(d: string, k: string, f: string, b: string): string } }).kataFake;
    const deck = await fake.createDeck("Capitals", null);
    const id = fake.addCard(deck, "basic", "Capital of Australia?", "Canberra");
    window.dispatchEvent(new Event("focus"));
    return id;
  });
  await page.locator("[data-page=home] [data-deck]").filter({ has: page.locator("[data-name]", { hasText: exactly("Capitals") }) }).click();
  await still(page);
  await top(page).locator("[data-mode=review]").click();
  await expect(card(page)).toBeVisible();
  await still(page);
  await layer(page).getByRole("button", { name: "Session menu" }).click();
  await page.getByRole("menuitem", { name: "Edit this card" }).click();
  const editor = layer(page).locator("[data-review-editor]");
  await expect(editor).toBeVisible();
  await page.evaluate((id) => (window as unknown as { kataFake: { editBack(id: string, back: string): void } }).kataFake.editBack(id, "Canberra, said elsewhere"), id);
  await editor.locator("[data-field=back] .cm-content").click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.type(" (mine)");
  await expect(editor.locator("[data-changed-elsewhere]")).toBeVisible();
  await editor.getByRole("button", { name: "Done" }).click();
  const held = editor.locator("[data-leave-held]");
  await expect(held).toContainText("isn't saved");
  await expect(editor.locator("[data-field=back] .cm-content")).toHaveText("Canberra (mine)");
  // Another app asks to show a card meanwhile, which waits on the same question.
  await page.evaluate((id) => (window as unknown as { kataFake: { browseAsked(text: string, card: string): void } }).kataFake.browseAsked("", id), id);
  await held.getByRole("button", { name: "Leave without saving" }).click();
  await expect(editor).toHaveCount(0);
  await expect(card(page)).toBeVisible();
});

for (const move of ["asked_again", "edited"] as const) {
  test(`a_card_deleted_while_editing_in_review_is_added_again_once_and_the_next_${move}`, async ({ page }) => {
    await page.goto("/?library=empty");
    await page.waitForFunction(() => "kataFake" in window);
    const id = await page.evaluate(async () => {
      const fake = (window as unknown as { kataFake: { createDeck(n: string, c: null): Promise<string>; addCard(d: string, k: string, f: string, b: string): string } }).kataFake;
      const deck = await fake.createDeck("Capitals", null);
      fake.addCard(deck, "basic", "Capital of Peru?", "Lima");
      const id = fake.addCard(deck, "basic", "Capital of Australia?", "Canberra");
      window.dispatchEvent(new Event("focus"));
      return id;
    });
    await page.locator("[data-page=home] [data-deck]").filter({ has: page.locator("[data-name]", { hasText: exactly("Capitals") }) }).click();
    await still(page);
    await top(page).locator("[data-mode=review]").click();
    await expect(card(page)).toBeVisible();
    await still(page);
    const front = await card(page).locator("[data-front]").innerText();
    const shown = front === "Capital of Australia?" ? id : null;
    await layer(page).locator("[data-show]").click();
    await expect(layer(page).locator("[data-show]")).toHaveCount(0);
    await layer(page).getByRole("button", { name: "Session menu" }).click();
    await page.getByRole("menuitem", { name: "Edit this card" }).click();
    const editor = layer(page).locator("[data-review-editor]");
    await expect(editor).toBeVisible();
    await page.evaluate(
      ([id, front]) => {
        const fake = (window as unknown as { kataFake: { deleteCard(id: string): void; browse(q: object, a: null, l: number): Promise<{ rows: { id: string }[] }>; cardForEdit(id: string): Promise<{ front: string } | null> } }).kataFake;
        void (async () => {
          let target = id;
          if (!target) {
            for (const r of (await fake.browse({ text: "", deck: null }, null, 10)).rows) {
              if ((await fake.cardForEdit(r.id))?.front === front) {
                target = r.id;
              }
            }
          }
          fake.deleteCard(target ?? "");
        })();
      },
      [shown, front] as const,
    );
    await editor.locator("[data-field=front] .cm-content").click();
    await page.keyboard.press("ControlOrMeta+End");
    await page.keyboard.type(" (mine)");
    const gone = editor.locator("[data-card-gone]");
    await gone.getByRole("button", { name: "Add it as a new card" }).click();
    // Added once, and the editor closes: nothing typed after would be saved.
    await expect(editor).toHaveCount(0);
    await expect(layer(page).locator("[data-added-again]")).toHaveText("Added as a new card.");
    // The next card comes with its answer hidden, though the last one's was showing.
    await expect(card(page).locator("[data-front]")).not.toHaveText(front);
    const next = await card(page).locator("[data-front]").innerText();
    await expect(layer(page).locator("[data-show]")).toBeVisible();
    const fronts = await page.evaluate(async () => {
      const fake = (window as unknown as { kataFake: { browse(q: object, a: null, l: number): Promise<{ rows: { id: string }[] }>; cardForEdit(id: string): Promise<{ front: string } | null> } }).kataFake;
      const rows = (await fake.browse({ text: "", deck: null }, null, 10)).rows;
      return Promise.all(rows.map(async (r) => (await fake.cardForEdit(r.id))?.front));
    });
    expect(fronts.filter((f) => f === `${front} (mine)`)).toHaveLength(1);
    // Said once: it goes with the next move.
    if (move === "asked_again") {
      // The only card left, so the same one comes back.
      await layer(page).locator("[data-show]").click();
      await layer(page).locator("[data-grade=again]").click();
      await expect(card(page).locator("[data-front]")).toHaveText(next);
      await expect(layer(page).locator("[data-show]")).toBeVisible();
    } else {
      await layer(page).getByRole("button", { name: "Session menu" }).click();
      await page.getByRole("menuitem", { name: "Edit this card" }).click();
      await expect(editor).toBeVisible();
      await editor.getByRole("button", { name: "Done" }).click();
      await expect(editor).toHaveCount(0);
      await expect(card(page).locator("[data-front]")).toHaveText(next);
    }
    await expect(layer(page).locator("[data-added-again]")).toHaveCount(0);
  });
}

test("done_in_review_waits_for_an_image_still_being_kept", async ({ page }) => {
  await page.goto("/?library=empty");
  await page.waitForFunction(() => "kataFake" in window);
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: { createDeck(n: string, c: null): Promise<string>; addCard(d: string, k: string, f: string, b: string): string } }).kataFake;
    const id = await fake.createDeck("Capitals", null);
    fake.addCard(id, "basic", "Capital of Australia?", "Canberra");
    window.dispatchEvent(new Event("focus"));
  });
  await page.locator("[data-page=home] [data-deck]").filter({ has: page.locator("[data-name]", { hasText: exactly("Capitals") }) }).click();
  await still(page);
  await top(page).locator("[data-mode=review]").click();
  await expect(card(page).locator("[data-front]")).toHaveText("Capital of Australia?");
  await still(page);
  await layer(page).getByRole("button", { name: "Session menu" }).click();
  await page.getByRole("menuitem", { name: "Edit this card" }).click();
  const editor = layer(page).locator("[data-review-editor]");
  await expect(editor.getByRole("heading", { name: "Edit card" })).toBeVisible();
  await page.evaluate(() => (window as unknown as { kataFake: { slowWrites(ms: number): void } }).kataFake.slowWrites(300));
  const back = editor.locator("[data-field=back] .cm-content");
  await back.click();
  await back.evaluate((content) => {
    const png = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13]);
    const event = new Event("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(event, "clipboardData", { value: { files: [new File([png], "chart.png", { type: "image/png" })], types: ["Files"], getData: () => "" } });
    content.dispatchEvent(event);
  });
  // Done straight away, before the image is kept.
  await editor.getByRole("button", { name: "Done" }).click();
  await expect(editor).toHaveCount(0);
  const stored = await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: { browse(q: object, a: null, n: number): Promise<{ rows: { id: string }[] }>; cardForEdit(id: string): Promise<{ back: string } | null> } }).kataFake;
    const rows = (await fake.browse({ text: "", deck: null }, null, 10)).rows;
    return (await fake.cardForEdit(rows[0]?.id ?? ""))?.back;
  });
  expect(stored).toMatch(/!\[\]\(media\/[0-9a-f]{64}\.png\)/);
});

test("done_in_review_with_an_image_still_being_kept_never_closes_on_a_failed_save", async ({ page }) => {
  await page.goto("/?library=empty");
  await page.waitForFunction(() => "kataFake" in window);
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: { createDeck(n: string, c: null): Promise<string>; addCard(d: string, k: string, f: string, b: string): string } }).kataFake;
    const id = await fake.createDeck("Capitals", null);
    fake.addCard(id, "basic", "Capital of Australia?", "Canberra");
    window.dispatchEvent(new Event("focus"));
  });
  await page.locator("[data-page=home] [data-deck]").filter({ has: page.locator("[data-name]", { hasText: exactly("Capitals") }) }).click();
  await still(page);
  await top(page).locator("[data-mode=review]").click();
  await expect(card(page).locator("[data-front]")).toHaveText("Capital of Australia?");
  await still(page);
  await layer(page).getByRole("button", { name: "Session menu" }).click();
  await page.getByRole("menuitem", { name: "Edit this card" }).click();
  const editor = layer(page).locator("[data-review-editor]");
  await expect(editor.getByRole("heading", { name: "Edit card" })).toBeVisible();
  await page.evaluate(() => (window as unknown as { kataFake: { slowWrites(ms: number): void } }).kataFake.slowWrites(300));
  const back = editor.locator("[data-field=back] .cm-content");
  await back.click();
  await back.evaluate((content) => {
    const png = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13]);
    const event = new Event("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(event, "clipboardData", { value: { files: [new File([png], "chart.png", { type: "image/png" })], types: ["Files"], getData: () => "" } });
    content.dispatchEvent(event);
  });
  // The image is kept, but the card can't be saved: Done must say so, not close.
  await page.evaluate(() => (window as unknown as { kataFake: { failWrites(fail: boolean): void } }).kataFake.failWrites(true));
  await editor.getByRole("button", { name: "Done" }).click();
  await page.waitForTimeout(1_000);
  await expect(editor).toBeVisible();
  await expect(layer(page)).toContainText("saved");
});

test("leaving_a_tag_behind_in_review_still_keeps_an_image_on_its_way", async ({ page }) => {
  await page.goto("/?library=empty");
  await page.waitForFunction(() => "kataFake" in window);
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: { createDeck(n: string, c: null): Promise<string>; addCard(d: string, k: string, f: string, b: string): string } }).kataFake;
    const id = await fake.createDeck("Capitals", null);
    fake.addCard(id, "basic", "Capital of Australia?", "Canberra");
    window.dispatchEvent(new Event("focus"));
  });
  await page.locator("[data-page=home] [data-deck]").filter({ has: page.locator("[data-name]", { hasText: exactly("Capitals") }) }).click();
  await still(page);
  await top(page).locator("[data-mode=review]").click();
  await expect(card(page).locator("[data-front]")).toHaveText("Capital of Australia?");
  await still(page);
  await layer(page).getByRole("button", { name: "Session menu" }).click();
  await page.getByRole("menuitem", { name: "Edit this card" }).click();
  const editor = layer(page).locator("[data-review-editor]");
  await expect(editor.getByRole("heading", { name: "Edit card" })).toBeVisible();
  await editor.locator("details.more").evaluate((el) => ((el as HTMLDetailsElement).open = true));
  await editor.getByRole("textbox", { name: "Tags" }).fill("x".repeat(121));
  await editor.getByRole("button", { name: "Done" }).click();
  const held = editor.locator("[data-leave-held]");
  await expect(held).toContainText("A tag isn't saved: it's too long.");
  await page.evaluate(() => (window as unknown as { kataFake: { slowWrites(ms: number): void } }).kataFake.slowWrites(300));
  const back = editor.locator("[data-field=back] .cm-content");
  await back.click();
  await back.evaluate((content) => {
    const png = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13]);
    const event = new Event("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(event, "clipboardData", { value: { files: [new File([png], "chart.png", { type: "image/png" })], types: ["Files"], getData: () => "" } });
    content.dispatchEvent(event);
  });
  // Left before the image is kept: only the tag is left behind.
  await held.getByRole("button", { name: /^Leave without/ }).click();
  await expect(editor).toHaveCount(0);
  const stored = () =>
    page.evaluate(async () => {
      const fake = (window as unknown as { kataFake: { browse(q: object, a: null, n: number): Promise<{ rows: { id: string }[] }>; cardForEdit(id: string): Promise<{ back: string; tags: string[] } | null> } }).kataFake;
      const rows = (await fake.browse({ text: "", deck: null }, null, 10)).rows;
      return fake.cardForEdit(rows[0]?.id ?? "");
    });
  await expect.poll(async () => (await stored())?.back).toMatch(/!\[\]\(media\/[0-9a-f]{64}\.png\)/);
  expect((await stored())?.tags).toEqual([]);
});

interface TimeFake {
  createDeck(name: string, collection: null): Promise<string>;
  addCard(deck: string, kind: string, front: string, back: string): string;
  setSetting(name: string, value: string): Promise<void>;
  answerElsewhere(prompt: { card: string; key: string }, grade: string, durationMs: number, at: number): void;
}

test("past_the_daily_time_the_session_says_so_once_and_keeps_asking", async ({ page }) => {
  await page.goto("/?library=empty");
  await page.waitForFunction(() => "kataFake" in window);
  const ids = await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: TimeFake }).kataFake;
    const deck = await fake.createDeck("Words", null);
    const ids = Array.from({ length: 20 }, (_, i) => fake.addCard(deck, "basic", `Word ${String(i)}`, "Meaning"));
    await fake.setSetting("daily_minutes", "5");
    // Four of the five minutes went on another device, a minute an answer: a minute is left.
    for (const card of ids.slice(0, 4)) fake.answerElsewhere({ card, key: "front" }, "good", 60_000, Date.now());
    window.dispatchEvent(new Event("focus"));
    return ids;
  });
  await expect(page.locator("[data-page=home] [data-ready-time]")).toHaveText("1 min");
  await page.locator("[data-page=home] [data-review-open]").click();
  await expect(card(page)).toBeVisible();
  await still(page);
  // The last minute goes elsewhere too, while this session is open.
  await page.evaluate((card) => {
    (window as unknown as { kataFake: TimeFake }).kataFake.answerElsewhere({ card, key: "front" }, "good", 60_000, Date.now());
  }, ids[19] ?? "");
  const note = layer(page).locator("[data-time-note]");
  for (let i = 0; i < 10 && !(await note.isVisible()); i += 1) {
    await reveal(page);
    await page.keyboard.press("2");
    await expect(card(page)).not.toHaveAttribute("data-shown");
  }
  await expect(note).toHaveText("That's your 5 minutes. Keep going if you like.");
  await expect(card(page)).toBeVisible();
  await reveal(page);
  await page.keyboard.press("2");
  await expect(note).toHaveCount(0);
  await expect(card(page)).toBeVisible();
  // Closed, Home says the day's time is done and still offers more.
  await layer(page).locator("[data-review-close]").click();
  await expect(layer(page)).toHaveCount(0);
  await expect(page.locator("[data-page=home] [data-time-used]")).toContainText("That's today's time");
  const keepGoing = page.locator("[data-page=home] [data-keep-going]");
  await expect(keepGoing).toBeVisible();
  // Raised off the panel it sits in, so it reads as a button.
  const ground = (el: Element) => getComputedStyle(el).backgroundColor;
  const drawn = await keepGoing.evaluate(ground);
  expect(drawn).not.toBe("rgba(0, 0, 0, 0)");
  expect(drawn).not.toBe(await page.locator("[data-page=home] [data-ready]").evaluate(ground));
});

test("with_minutes_left_the_session_carries_on_and_ends_done_for_today", async ({ page }) => {
  await page.goto("/?library=empty");
  await page.waitForFunction(() => "kataFake" in window);
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: TimeFake }).kataFake;
    const deck = await fake.createDeck("Words", null);
    for (let i = 0; i < 30; i += 1) fake.addCard(deck, "basic", `Word ${String(i)}`, "Meaning");
    await fake.setSetting("daily_minutes", "5");
    window.dispatchEvent(new Event("focus"));
  });
  await page.locator("[data-page=home] [data-review-open]").click();
  await expect(card(page)).toBeVisible();
  await still(page);
  // Five minutes hold 12 new cards at 25 s each; quick answers leave time for more.
  const first = await left(page);
  // Each frame painted with the reading note in place of a card: a visible break.
  await page.evaluate(() => {
    const seen: string[] = [];
    (window as unknown as { kataBreaks: string[] }).kataBreaks = seen;
    const frame = () => {
      if (document.querySelector("[data-review] [data-reading]")) seen.push("reading");
      requestAnimationFrame(frame);
    };
    requestAnimationFrame(frame);
  });
  const done = layer(page).locator("[data-review-done]");
  let answered = 0;
  for (; answered < 60; answered += 1) {
    await expect(card(page).or(done)).toBeVisible();
    if (await done.isVisible()) break;
    const now = await shown(page);
    await reveal(page);
    await page.keyboard.press("2");
    await expect.poll(async () => ((await card(page).count()) === 0 ? "" : shown(page))).not.toBe(now);
  }
  expect(answered).toBeGreaterThan(first);
  await expect(done.getByRole("heading", { level: 2 })).toHaveText("Done for today");
  expect(await page.evaluate(() => (window as unknown as { kataBreaks: string[] }).kataBreaks)).toEqual([]);
});

test("carrying_on_with_minutes_left_stops_at_cards_per_session", async ({ page }) => {
  await chooseInSettings(page, "Review due", "20");
  await page.goto("/?library=empty");
  await page.waitForFunction(() => "kataFake" in window);
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: TimeFake }).kataFake;
    const deck = await fake.createDeck("Words", null);
    for (let i = 0; i < 30; i += 1) fake.addCard(deck, "basic", `Word ${String(i)}`, "Meaning");
    await fake.setSetting("daily_minutes", "5");
    window.dispatchEvent(new Event("focus"));
  });
  await page.locator("[data-page=home] [data-review-open]").click();
  await expect(card(page)).toBeVisible();
  // Five minutes hold 12 new cards at 25 s each; quick answers leave time for more, up to the 20 a session asks.
  const done = layer(page).locator("[data-review-done]");
  let answered = 0;
  for (; answered < 40; answered += 1) {
    await expect(card(page).or(done)).toBeVisible();
    if (await done.isVisible()) break;
    const now = await shown(page);
    await reveal(page);
    await page.keyboard.press("2");
    await expect.poll(async () => ((await card(page).count()) === 0 ? "" : shown(page))).not.toBe(now);
  }
  expect(answered).toBe(20);
  // Stopped at the limit with minutes left and cards still offered: not done for the day.
  await expect(done.getByRole("heading", { level: 2 })).toHaveText("Done for now");
});

test("a_day_that_cant_be_read_again_ends_done_for_now", async ({ page }) => {
  await page.goto("/?library=empty");
  await page.waitForFunction(() => "kataFake" in window);
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: TimeFake }).kataFake;
    const deck = await fake.createDeck("Words", null);
    for (let i = 0; i < 30; i += 1) fake.addCard(deck, "basic", `Word ${String(i)}`, "Meaning");
    await fake.setSetting("daily_minutes", "5");
    window.dispatchEvent(new Event("focus"));
  });
  await page.locator("[data-page=home] [data-review-open]").click();
  await expect(card(page)).toBeVisible();
  // Once the session has begun, the day can't be read again: whether it is done is unknown.
  await page.evaluate(() => {
    const fake = (window as unknown as { kataFake: { today: () => Promise<never> } }).kataFake;
    fake.today = () => Promise.reject(new Error("the library couldn't be read"));
  });
  const done = layer(page).locator("[data-review-done]");
  for (let answered = 0; answered < 40; answered += 1) {
    await expect(card(page).or(done)).toBeVisible();
    if (await done.isVisible()) break;
    const now = await shown(page);
    await reveal(page);
    await page.keyboard.press("2");
    await expect.poll(async () => ((await card(page).count()) === 0 ? "" : shown(page))).not.toBe(now);
  }
  await expect(done.getByRole("heading", { level: 2 })).toHaveText("Done for now");
});

test("review_waits_for_answers_that_cant_be_saved_then_shows_the_cards", async ({ page }) => {
  await review(page);
  await fake(page).failWrites(true);
  await goodByMouse(page);
  // Closed anyway: the answer still waits to be saved.
  await page.keyboard.press("Escape");
  await layer(page).locator("[data-unsaved]").getByRole("button", { name: "Close anyway" }).click();
  await expect(layer(page)).toHaveCount(0);
  // The deck's Review due says so too, and keeps focus drawn as the note.
  await expect(top(page).locator("[data-mode=review]")).toContainText("Saving your last answers first.");
  await expect(top(page).locator("[data-mode=review]")).toBeFocused();
  // Typed opens and says it in Review.
  await top(page).locator("[data-mode=typed]").click();
  const note = layer(page).locator("[data-answers-waiting]");
  await expect(note).toContainText("Saving your last answers first.");
  await expect(note).toContainText("1 answer isn't saved yet.");
  await expect(card(page)).toHaveCount(0);
  // Still failing: said again, and focus stays on Try again.
  await note.getByRole("button", { name: "Try again" }).click();
  await expect(note.getByRole("button", { name: "Try again" })).toBeFocused();
  await fake(page).failWrites(false);
  await page.keyboard.press("Enter");
  await expect(card(page)).toBeVisible();
  await expect(note).toHaveCount(0);
  expect(await fake(page).answers()).toBe(1);
});

test("review_begun_just_after_the_device_moves_to_a_zone_kata_doesnt_know_counts_in_utc_and_begins", async ({ page }) => {
  await page.addInitScript(() => {
    // The device's zone, which the test moves as a flight would.
    const resolved = Intl.DateTimeFormat.prototype.resolvedOptions;
    const w = window as unknown as { kataZone: string | null };
    w.kataZone = null;
    Intl.DateTimeFormat.prototype.resolvedOptions = function (this: Intl.DateTimeFormat) {
      const options = resolved.call(this);
      return w.kataZone === null ? options : { ...options, timeZone: w.kataZone };
    };
  });
  await page.goto("/");
  await expect(page.locator("[data-review-open]")).toBeVisible();
  // Moved before the library's next read notices.
  await page.evaluate(() => {
    (window as unknown as { kataZone: string }).kataZone = "Etc/Unknown";
  });
  await page.locator("[data-review-open]").click();
  await expect(card(page)).toBeVisible();
  await expect(layer(page).getByText("Your cards couldn't be read.")).toHaveCount(0);
});

test("try_again_before_review_begins_that_fails_again_keeps_focus_on_it", async ({ page }) => {
  await review(page);
  await fake(page).failWrites(true);
  await goodByMouse(page);
  await page.keyboard.press("Escape");
  await layer(page).locator("[data-unsaved]").getByRole("button", { name: "Close anyway" }).click();
  await expect(layer(page)).toHaveCount(0);
  await top(page).locator("[data-mode=typed]").click();
  const note = layer(page).locator("[data-answers-waiting]");
  await expect(note).toBeVisible();
  await fake(page).slowWrites(300);
  const again = note.getByRole("button", { name: "Try again" });
  await again.focus();
  await page.keyboard.press("Enter");
  // Failed again, a few frames later: the note comes back with focus on
  // its Try again, never on the page.
  await expect(note).toHaveCount(0);
  await expect(again).toBeFocused();
});
