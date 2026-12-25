// SPDX-License-Identifier: AGPL-3.0-or-later
// Typed answer and multiple choice over decks made for each test: each
// verdict, and the one review it sends to the core with its mode.
import { expect, test, type Locator, type Page } from "@playwright/test";
import { openTopic } from "./open-settings";

interface Answer {
  card: string;
  key: string;
  grade: string;
  mode: string;
}

interface Fake {
  createDeck(name: string, collection: string | null): Promise<string>;
  addCard(deck: string, kind: string, front: string, back: string): string;
  answers(): Answer[];
  deleteCard(card: string): void;
  editBack(card: string, back: string): void;
  failWrites(fail: boolean): void;
  slowWrites(ms: number): void;
  slowChecks(ms: number): void;
}

const WORDS: [string, string][] = [
  ["Coffee in French", "café"],
  ["Tea in French", "thé"],
  ["Bread in Spanish", "pan"],
  ["Water in Spanish", "agua"],
  ["Cat in German", "Katze"],
];
const ANSWERS = new Map(WORDS);

function exactly(name: string): RegExp {
  return new RegExp(`^${name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}$`);
}

const top = (page: Page) => page.locator("[data-page][data-top]");
const layer = (page: Page) => page.locator("[data-review]");
const field = (page: Page) => layer(page).getByRole("textbox", { name: "Your answer" });
const verdict = (page: Page) => layer(page).locator("[data-verdict]");

async function still(page: Page): Promise<void> {
  await expect.poll(() => page.evaluate(() => document.getAnimations().filter((a) => a.playState === "running").length)).toBe(0);
}

/** Make decks of basic cards in an empty library, then open the first's page. */
async function decks(page: Page, made: Record<string, [string, string][]>): Promise<Locator> {
  await page.goto("/?library=empty");
  await page.waitForFunction(() => "kataFake" in window);
  await page.evaluate(async (all) => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    for (const [name, cards] of Object.entries(all)) {
      const id = await fake.createDeck(name, null);
      for (const [front, back] of cards) {
        fake.addCard(id, "basic", front, back);
      }
    }
    window.dispatchEvent(new Event("focus"));
  }, made);
  return openDeck(page, Object.keys(made)[0] ?? "");
}

async function openDeck(page: Page, name: string): Promise<Locator> {
  await page.locator("[data-page=home] [data-deck]").filter({ has: page.locator("[data-name]", { hasText: exactly(name) }) }).click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText(name);
  await still(page);
  return top(page);
}

async function practise(page: Page, deck: Locator, mode: string): Promise<void> {
  await deck.locator(`[data-mode=${mode}]`).click();
  await expect(layer(page).locator("[data-review-card], [data-match-board]")).toBeVisible();
  await still(page);
}

async function front(page: Page): Promise<string> {
  return ((await layer(page).locator("[data-review-card] [data-front]").textContent()) ?? "").trim();
}

async function answerOf(page: Page): Promise<string> {
  const answer = ANSWERS.get(await front(page));
  if (answer === undefined) throw new Error("an unknown card");
  return answer;
}

async function answers(page: Page): Promise<Answer[]> {
  return page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.answers());
}

async function type(page: Page, text: string): Promise<void> {
  await field(page).fill(text);
  await field(page).press("Enter");
}

test("a_right_typed_answer_is_good", async ({ page }) => {
  const deck = await decks(page, { Words: WORDS });
  await practise(page, deck, "typed");
  await expect(field(page)).toBeFocused();
  await expect(field(page)).toHaveAttribute("placeholder", "Type your answer");
  for (const [name, value] of [["autocomplete", "off"], ["autocapitalize", "off"], ["spellcheck", "false"], ["autocorrect", "off"]] as const) {
    await expect(field(page)).toHaveAttribute(name, value);
  }
  const shown = await front(page);
  await type(page, ` ${(await answerOf(page)).toUpperCase()}. `);
  await expect(verdict(page)).toHaveText("Correct");
  await expect(layer(page).locator("[data-answer]")).toBeVisible();
  await page.keyboard.press("Enter");
  await expect.poll(() => front(page)).not.toBe(shown);
  expect(await answers(page)).toEqual([expect.objectContaining({ grade: "good", mode: "typed" })]);
});

test("wrong_then_right_counts_as_again", async ({ page }) => {
  const deck = await decks(page, { Words: WORDS });
  await practise(page, deck, "typed");
  const left = await layer(page).locator("[data-left]").textContent();
  await type(page, "nothing like it");
  await expect(verdict(page)).toHaveText("Not quite. Have another go.");
  await expect(layer(page).locator("[data-answer]")).toBeHidden();
  await expect(field(page)).toBeFocused();
  await type(page, await answerOf(page));
  await expect(verdict(page)).toHaveText("Correct on try 2. It comes back later this session.");
  await layer(page).locator("[data-continue]").click();
  // It comes back, so nothing fewer is left.
  await expect(layer(page).locator("[data-left]")).toHaveText(left ?? "");
  expect(await answers(page)).toEqual([expect.objectContaining({ grade: "again", mode: "typed" })]);
});

test("retry_off_shows_the_answer_at_once", async ({ page }) => {
  await page.goto("/");
  await openTopic(page, "study-sessions");
  await top(page).locator("[data-retry]").click();
  await expect(top(page).locator("[data-retry]")).toHaveAttribute("aria-checked", "false");
  const deck = await decks(page, { Words: WORDS });
  await practise(page, deck, "typed");
  await type(page, "zzz");
  await expect(verdict(page)).toHaveText("Not quite. You typed “zzz”.");
  await expect(layer(page).locator("[data-answer]")).toBeVisible();
  await page.keyboard.press("Enter");
  expect(await answers(page)).toEqual([expect.objectContaining({ grade: "again", mode: "typed" })]);
});

test("accents_off_takes_cafe_for_café", async ({ page }) => {
  const deck = await decks(page, { Coffee: [["Coffee in French", "café"]] });
  await practise(page, deck, "typed");
  await type(page, "cafe");
  await expect(verdict(page)).toHaveText("Not quite. Have another go.");
  await layer(page).getByRole("button", { name: "Session menu" }).click();
  const accents = layer(page).getByRole("menuitemcheckbox", { name: "Accents count" });
  await expect(accents).toHaveAttribute("aria-checked", "true");
  await accents.click();
  await type(page, "cafe");
  await expect(verdict(page)).toHaveText(/^Correct/);
  await page.keyboard.press("Escape");
  await expect(layer(page)).toHaveCount(0);
  await openTopic(page, "study-sessions");
  await expect(top(page).locator("[data-accents]")).toHaveAttribute("aria-checked", "false");
});

test("an_empty_answer_is_not_checked", async ({ page }) => {
  const deck = await decks(page, { Words: WORDS });
  await practise(page, deck, "typed");
  await type(page, "   ");
  await expect(verdict(page)).toHaveCount(0);
  await expect(field(page)).toBeFocused();
  expect(await answers(page)).toEqual([]);
});

test("choice_keys_pick_and_continue", async ({ page }) => {
  const deck = await decks(page, { Words: WORDS });
  await practise(page, deck, "multiple_choice");
  const options = layer(page).locator("[data-option]");
  await expect(options).toHaveCount(4);
  const pick = async (right: boolean) => {
    const texts = (await options.allTextContents()).map((t) => t.replace(/^\d/, "").trim());
    const answer = await answerOf(page);
    const at = right ? texts.indexOf(answer) : texts.findIndex((t) => t !== answer);
    await page.keyboard.press(String(at + 1));
    await expect(layer(page).locator("[data-option][data-right]")).toContainText(answer);
    await expect(options.first()).toBeDisabled();
    if (!right) {
      await expect(layer(page).locator("[data-option][data-wrong]")).toHaveCount(1);
    }
    const shown = await front(page);
    await page.keyboard.press("Enter");
    await expect.poll(() => front(page)).not.toBe(shown);
  };
  await pick(true);
  await pick(false);
  expect((await answers(page)).map((a) => [a.grade, a.mode])).toEqual([
    ["good", "multiple_choice"],
    ["again", "multiple_choice"],
  ]);
});

test("a_deck_that_suits_no_mode_says_why", async ({ page }) => {
  const long = "a sentence far too long to type out in a practice session, by any measure at all";
  const deck = await decks(page, {
    Long: [
      ["First", long],
      ["Second", `${long}, again`],
    ],
    Pair: [
      ["One", "uno"],
      ["Two", "dos"],
    ],
  });
  for (const mode of ["typed", "multiple_choice"]) {
    await expect(deck.locator(`[data-mode=${mode}]`)).toContainText("No cards with short answers yet.");
    await expect(deck.locator(`[data-mode=${mode}]`)).toBeDisabled();
  }
  await deck.getByRole("button", { name: /^Back to / }).click();
  const pair = await openDeck(page, "Pair");
  await expect(pair.locator("[data-mode=multiple_choice]")).toContainText("Needs 4 different answers.");
  await expect(pair.locator("[data-mode=multiple_choice]")).toBeDisabled();
  await expect(pair.locator("[data-mode=typed]")).toBeEnabled();
  await expect(layer(page)).toHaveCount(0);
});

const tile = (page: Page, side: "question" | "answer", text: string) =>
  layer(page)
    .locator(`[data-tile=${side}]:not([data-matched])`)
    .filter({ hasText: exactly(text) });

/** The questions on the board, unmatched. */
async function questions(page: Page): Promise<string[]> {
  return (await layer(page).locator("[data-tile=question]:not([data-matched])").allTextContents()).map((t) => t.trim());
}

test("matching_a_pair_clears_it", async ({ page }) => {
  const deck = await decks(page, { Words: WORDS });
  await practise(page, deck, "match");
  await expect(layer(page).locator("[data-match-board]")).toBeVisible();
  const asked = await questions(page);
  expect(asked.length).toBe(Math.min(WORDS.length, (page.viewportSize()?.width ?? 0) >= 760 ? 6 : 4));
  const [first] = asked;
  await tile(page, "question", first ?? "").click();
  await expect(tile(page, "question", first ?? "")).toHaveAttribute("aria-pressed", "true");
  await tile(page, "answer", ANSWERS.get(first ?? "") ?? "").click();
  await expect(layer(page).locator("[data-tile][data-matched]")).toHaveCount(2);
  expect(await questions(page)).toEqual(asked.slice(1));
  expect(await answers(page)).toEqual([expect.objectContaining({ grade: "good", mode: "match" })]);
});

test("match_shows_a_long_prompt_in_full", async ({ page }) => {
  const long = "Which French word names the drink made by pouring hot water through ground roasted beans, served small and strong in the morning";
  const deck = await decks(page, { Words: [[long, "café"], ...WORDS.slice(1)] });
  await practise(page, deck, "match");
  const shown = layer(page).locator("[data-tile=question]").filter({ hasText: "ground roasted beans" });
  await expect(shown).toBeVisible();
  // The whole prompt shows: nothing is cut off inside the tile.
  const cut = await shown.evaluate((el) => {
    const html = el.querySelector(".card-html") ?? el;
    return [html.scrollHeight - html.clientHeight, el.scrollHeight - el.clientHeight];
  });
  expect(cut).toEqual([0, 0]);
});

test("match_shows_a_long_code_line_in_full", async ({ page }) => {
  await page.setViewportSize({ width: 360, height: 640 });
  const deck = await decks(page, { Words: WORDS });
  await practise(page, deck, "match");
  const shown = layer(page).locator("[data-tile=question]").first();
  await expect(shown).toBeVisible();
  // The made-up core writes no code blocks, so the tile is given what the
  // core writes for one: a code line far wider than a phone's tile.
  const cut = await shown.evaluate((el) => {
    const html = el.querySelector(".card-html");
    if (!html) return null;
    html.innerHTML = '<pre><code class="language-rust">let total = items.iter().map(|item| item.price * item.count).sum::&lt;u32&gt;();</code></pre>';
    const pre = html.querySelector("pre");
    return pre ? [pre.scrollWidth - pre.clientWidth, el.scrollWidth - el.clientWidth] : null;
  });
  // Every character shows: nothing runs past the tile's edge.
  expect(cut).toEqual([0, 0]);
});

const SIZES: [number, number][] = [
  [360, 640],
  [1024, 600],
];

for (const [width, height] of SIZES) {
  test(`match_tiles_taller_than_the_screen_can_all_be_reached_at_${String(width)}`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    const tail = ", a prompt written out at length so that its tile has to grow to several lines to hold it all".repeat(width > 760 ? 3 : 1);
    const deck = await decks(page, { Words: WORDS.map(([front, back]): [string, string] => [`${front}${tail}`, back]) });
    await practise(page, deck, "match");
    const tiles = layer(page).locator("[data-tile]");
    await expect(tiles.first()).toBeVisible();
    // The board is taller than the room it has, so it must scroll.
    const board = layer(page).locator("[data-match-board]");
    expect(await board.evaluate((el) => el.scrollHeight > el.clientHeight)).toBe(true);
    for (const shown of await tiles.all()) {
      await shown.scrollIntoViewIfNeeded();
      const box = await shown.boundingBox();
      expect(box !== null && box.y >= 0 && box.y + box.height <= height).toBe(true);
    }
  });
}

test("a_wrong_pair_counts_both_as_again", async ({ page }) => {
  const deck = await decks(page, { Words: WORDS });
  await practise(page, deck, "match");
  const [a, b] = await questions(page);
  await tile(page, "question", a ?? "").click();
  await tile(page, "answer", ANSWERS.get(b ?? "") ?? "").click();
  await expect(layer(page).locator("[data-tile][data-matched]")).toHaveCount(0);
  await expect(layer(page).locator("[data-tile][aria-pressed=true]")).toHaveCount(0);
  expect(await answers(page)).toEqual([]);
  for (const question of [a, b]) {
    await tile(page, "question", question ?? "").click();
    await tile(page, "answer", ANSWERS.get(question ?? "") ?? "").click();
  }
  expect((await answers(page)).map((r) => [r.grade, r.mode])).toEqual([
    ["again", "match"],
    ["again", "match"],
  ]);
});

test("match_by_keyboard_alone", async ({ page }) => {
  const deck = await decks(page, { Words: WORDS });
  await practise(page, deck, "match");
  const [first] = await questions(page);
  const want = ANSWERS.get(first ?? "") ?? "";
  const focused = () => page.evaluate(() => document.activeElement?.textContent?.trim() ?? "");
  const tabTo = async (text: string) => {
    for (let i = 0; i < 16 && (await focused()) !== text; i += 1) {
      await page.keyboard.press("Tab");
    }
    expect(await focused()).toBe(text);
  };
  await tabTo(first ?? "");
  await page.keyboard.press("Space");
  await tabTo(want);
  await page.keyboard.press("Enter");
  await expect(layer(page).locator("[data-tile][data-matched]")).toHaveCount(2);
  expect(await answers(page)).toEqual([expect.objectContaining({ grade: "good", mode: "match" })]);
});

test("a_finished_board_leads_to_the_next", async ({ page }) => {
  const many: [string, string][] = Array.from({ length: 9 }, (_, i) => [`Question ${String(i + 1)}`, `answer ${String(i + 1)}`]);
  const deck = await decks(page, { Many: many });
  await practise(page, deck, "match");
  const known = new Map(many);
  const seen = new Set<string>();
  for (let board = 0; board < 4 && seen.size < many.length; board += 1) {
    const asked = await questions(page);
    expect(asked.length).toBeGreaterThan(0);
    for (const question of asked) {
      seen.add(question);
      await tile(page, "question", question).click();
      await tile(page, "answer", known.get(question) ?? "").click();
    }
    if (seen.size < many.length) {
      await expect.poll(() => questions(page)).not.toEqual([]);
    }
  }
  expect(seen.size).toBe(many.length);
  await expect(layer(page).locator("[data-review-done]")).toBeVisible();
  expect((await answers(page)).length).toBe(many.length);
});

test("cram_asks_cards_that_are_not_due", async ({ page }) => {
  await page.goto("/?library=resting");
  const deck = await openDeck(page, "Spanish verbs");
  await expect(deck.locator("[data-figure=due] b")).toHaveText("0");
  await practise(page, deck, "cram");
  // Every card, none of them due: reversed cards ask twice.
  const count = async () => Number(/^(\d+) left$/.exec(((await layer(page).locator("[data-left]").textContent()) ?? "").trim())?.[1]);
  const all = await count();
  expect(all).toBeGreaterThanOrEqual(60);
  await page.keyboard.press("Space");
  await page.keyboard.press("2");
  await expect.poll(count).toBe(all - 1);
  expect(await answers(page)).toEqual([expect.objectContaining({ grade: "good", mode: "cram" })]);
});

test("practice_done_says_right_first_time", async ({ page }) => {
  const deck = await decks(page, { Words: WORDS });
  await practise(page, deck, "typed");
  const cards = layer(page).locator("[data-review-card]");
  for (let i = 0; i < 12 && (await cards.count()) > 0; i += 1) {
    const now = await front(page);
    if (i === 0) {
      await type(page, "not this");
      await expect(verdict(page)).toHaveText("Not quite. Have another go.");
    }
    await type(page, await answerOf(page));
    await layer(page).locator("[data-continue]").click();
    await expect.poll(async () => ((await cards.count()) === 0 ? "" : front(page))).not.toBe(now);
  }
  const done = layer(page).locator("[data-review-done]");
  await expect(done.getByRole("heading", { level: 2 })).toHaveText("Practice done");
  await expect(done).toContainText("4 of 5 right first time.");
  await expect(done.locator("[data-row=practised] b")).toHaveText("5 cards");
  await expect(done.locator("[data-row=right] b")).toHaveText("4");
  await expect(done.locator("[data-done-stamp]")).toHaveCount(0);
});

test("a_typed_card_deleted_mid_session_is_dropped", async ({ page }) => {
  const deck = await decks(page, { Words: WORDS });
  await practise(page, deck, "typed");
  const leftText = () => layer(page).locator("[data-left]").textContent();
  await expect(layer(page).locator("[data-left]")).toHaveText("5 left");
  const shown = await front(page);
  const prompt = (await layer(page).locator("[data-review-card]").getAttribute("data-prompt")) ?? "";
  await page.evaluate((card) => {
    (window as unknown as { kataFake: Fake }).kataFake.deleteCard(card);
  }, prompt.split("/")[0] ?? "");
  // Answered after the card was deleted elsewhere: dropped, and the session goes on.
  await type(page, "anything");
  await expect.poll(() => front(page)).not.toBe(shown);
  await expect.poll(leftText).toBe("4 left");
  expect(await answers(page)).toEqual([]);
});

test("a_typed_card_edited_to_have_no_typed_answer_isnt_graded", async ({ page }) => {
  const deck = await decks(page, { Words: WORDS });
  await practise(page, deck, "typed");
  const shown = await front(page);
  const prompt = (await layer(page).locator("[data-review-card]").getAttribute("data-prompt")) ?? "";
  await page.evaluate((card) => {
    (window as unknown as { kataFake: Fake }).kataFake.editBack(card, "A much longer answer than anyone would type into a field, well past sixty characters.");
  }, prompt.split("/")[0] ?? "");
  await type(page, "anything");
  // Not the person's miss: said so, and the card is set aside ungraded.
  await expect(verdict(page)).toHaveText("This card changed since it was shown, so it isn’t graded.");
  await layer(page).locator("[data-continue]").click();
  await expect.poll(() => front(page)).not.toBe(shown);
  await expect(layer(page).locator("[data-left]")).toHaveText("4 left");
  expect(await answers(page)).toEqual([]);
});

test("a_deleted_typed_card_never_comes_back", async ({ page }) => {
  const deck = await decks(page, { Pair: WORDS.slice(0, 2) });
  await practise(page, deck, "typed");
  // Its answer would be slow to be refused: no copy may come back meanwhile.
  await page.evaluate(() => {
    (window as unknown as { kataFake: Fake }).kataFake.slowWrites(5_000);
  });
  const gone = await front(page);
  const prompt = (await layer(page).locator("[data-review-card]").getAttribute("data-prompt")) ?? "";
  await page.evaluate((card) => {
    (window as unknown as { kataFake: Fake }).kataFake.deleteCard(card);
  }, prompt.split("/")[0] ?? "");
  await type(page, "anything");
  await expect.poll(() => front(page)).not.toBe(gone);
  await type(page, await answerOf(page));
  await layer(page).locator("[data-continue]").click();
  await expect(layer(page).locator("[data-review-done]")).toBeVisible();
});

test("a_typed_check_refused_while_closing_waits_changes_nothing", async ({ page }) => {
  const deck = await decks(page, { Words: WORDS });
  await practise(page, deck, "typed");
  await page.evaluate(() => {
    const made = (window as unknown as { kataFake: Fake }).kataFake;
    made.slowWrites(2_000);
    made.slowChecks(800);
  });
  // One answer saving, then a check under way for a card deleted meanwhile.
  await type(page, await answerOf(page));
  await layer(page).locator("[data-continue]").click();
  const shown = await front(page);
  const prompt = (await layer(page).locator("[data-review-card]").getAttribute("data-prompt")) ?? "";
  await page.evaluate((card) => {
    (window as unknown as { kataFake: Fake }).kataFake.deleteCard(card);
  }, prompt.split("/")[0] ?? "");
  await type(page, "anything");
  await page.keyboard.press("Escape");
  await expect(layer(page).locator("[data-closing]")).toBeVisible();
  // The refusal comes back while it waits: the card stays put.
  await page.waitForTimeout(1_000);
  if ((await layer(page).count()) > 0) {
    expect(await front(page)).toBe(shown);
  }
  await expect(layer(page)).toHaveCount(0);
});

test("match_says_what_happened_without_motion", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  const deck = await decks(page, { Words: WORDS });
  await practise(page, deck, "match");
  const status = layer(page).locator("[data-match-status]");
  await expect(status).toHaveAttribute("role", "status");
  const [a, b] = await questions(page);
  await tile(page, "question", a ?? "").click();
  await tile(page, "answer", ANSWERS.get(b ?? "") ?? "").click();
  await expect(status).toHaveText("Not a pair. Both come back later.");
  // The wrong tiles show it without moving.
  await expect(layer(page).locator("[data-tile][data-wrong]")).toHaveCount(2);
  await tile(page, "question", a ?? "").click();
  await expect(layer(page).locator("[data-tile][data-wrong]")).toHaveCount(0);
  await tile(page, "answer", ANSWERS.get(a ?? "") ?? "").click();
  const total = (await questions(page)).length + 1;
  await expect(status).toHaveText(`A pair. ${String(total - 1)} left on this board.`);
});

test("each_new_board_takes_focus", async ({ page }) => {
  const many: [string, string][] = Array.from({ length: 9 }, (_, i) => [`Question ${String(i + 1)}`, `answer ${String(i + 1)}`]);
  const deck = await decks(page, { Many: many });
  await practise(page, deck, "match");
  const known = new Map(many);
  const focusedTile = () => page.evaluate(() => document.activeElement?.getAttribute("data-tile") ?? "");
  await expect.poll(focusedTile).toBe("question");
  for (const question of await questions(page)) {
    await tile(page, "question", question).click();
    await tile(page, "answer", known.get(question) ?? "").click();
  }
  // The next board's first prompt, ready for the keyboard.
  await expect.poll(() => questions(page)).not.toEqual([]);
  await expect.poll(focusedTile).toBe("question");
});

test("choice_says_the_result_in_words", async ({ page }) => {
  const deck = await decks(page, { Words: WORDS });
  await practise(page, deck, "multiple_choice");
  const options = layer(page).locator("[data-option]");
  const result = layer(page).locator("[data-choice-result]");
  const texts = (await options.allTextContents()).map((t) => t.replace(/^\d/, "").trim());
  const answer = await answerOf(page);
  await options.nth(texts.findIndex((t) => t !== answer)).click();
  await expect(result).toHaveAttribute("role", "status");
  await expect(result).toHaveText(`Not quite. The answer is “${answer}”.`);
  const shown = await front(page);
  await page.keyboard.press("Enter");
  await expect.poll(() => front(page)).not.toBe(shown);
  const next = await answerOf(page);
  const now = (await options.allTextContents()).map((t) => t.replace(/^\d/, "").trim());
  await options.nth(now.indexOf(next)).click();
  await expect(result).toHaveText("Right.");
});

test("waiting_to_close_keeps_a_wrong_try", async ({ page }) => {
  const deck = await decks(page, { Words: WORDS });
  await practise(page, deck, "typed");
  const writes = (ms: number, fail: boolean) =>
    page.evaluate(
      ([wait, failing]) => {
        const fake = (window as unknown as { kataFake: Fake }).kataFake;
        fake.slowWrites(wait);
        fake.failWrites(failing);
      },
      [ms, fail] as const,
    );
  // The first answer is still being written (and will fail) when Escape comes.
  await writes(1_500, true);
  const first = await front(page);
  await type(page, await answerOf(page));
  await layer(page).locator("[data-continue]").click();
  await expect.poll(() => front(page)).not.toBe(first);
  await type(page, "nothing like it");
  await expect(verdict(page)).toHaveText("Not quite. Have another go.");
  const second = await front(page);
  await page.keyboard.press("Escape");
  await expect(layer(page).locator("[data-closing]")).toBeVisible();
  // Nothing is undone while it waits.
  await page.keyboard.press("ControlOrMeta+z");
  expect(await front(page)).toBe(second);
  await expect(layer(page).locator("[data-unsaved]")).toBeVisible();
  // The wrong try is remembered: the right answer now is "try 2", not first time.
  await writes(0, false);
  await expect(verdict(page)).toHaveText("Not quite. Have another go.");
  await type(page, await answerOf(page));
  await expect(verdict(page)).toHaveText("Correct on try 2. It comes back later this session.");
});

test("waiting_to_close_picks_nothing", async ({ page }) => {
  const deck = await decks(page, { Words: WORDS });
  await practise(page, deck, "multiple_choice");
  await page.evaluate(() => {
    (window as unknown as { kataFake: Fake }).kataFake.slowWrites(1_500);
  });
  const options = layer(page).locator("[data-option]");
  const first = await front(page);
  await page.keyboard.press("1");
  await page.keyboard.press("Enter");
  await expect.poll(() => front(page)).not.toBe(first);
  await page.keyboard.press("Escape");
  await expect(layer(page).locator("[data-closing]")).toBeVisible();
  // A number key picks nothing while closing waits.
  await page.keyboard.press("2");
  await expect(options.first()).toBeEnabled();
  await expect(layer(page).locator("[data-option][data-right], [data-option][data-wrong]")).toHaveCount(0);
  await expect(layer(page)).toHaveCount(0);
  expect((await answers(page)).length).toBe(1);
});

test("the_last_pair_on_a_board_is_said", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  const deck = await decks(page, { Words: WORDS.slice(0, 3) });
  await practise(page, deck, "match");
  for (const question of await questions(page)) {
    await tile(page, "question", question).click();
    await tile(page, "answer", ANSWERS.get(question) ?? "").click();
  }
  await expect(layer(page).locator("[data-match-status]")).toHaveText("A pair. That board is done.");
});

test("a_second_wrong_try_is_said_again", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  const deck = await decks(page, { Words: WORDS });
  await practise(page, deck, "match");
  const [a, b] = await questions(page);
  const wrong = async () => {
    await tile(page, "question", a ?? "").click();
    await tile(page, "answer", ANSWERS.get(b ?? "") ?? "").click();
  };
  await wrong();
  const status = layer(page).locator("[data-match-status]");
  await expect(status).toHaveText("Not a pair. Both come back later.");
  // Count what a screen reader hears change: the same words again must change the region.
  await status.evaluate((el) => {
    const counted = window as unknown as { changes: number };
    counted.changes = 0;
    new MutationObserver((records) => {
      counted.changes += records.length;
    }).observe(el, { childList: true, characterData: true, subtree: true });
  });
  await wrong();
  await expect(status).toHaveText("Not a pair. Both come back later.");
  await expect.poll(() => page.evaluate(() => (window as unknown as { changes: number }).changes)).toBeGreaterThan(0);
});

test("a_late_typed_refusal_leaves_the_card_now_shown_alone", async ({ page }) => {
  const deck = await decks(page, { Words: WORDS });
  await practise(page, deck, "typed");
  await page.evaluate(() => {
    (window as unknown as { kataFake: Fake }).kataFake.slowChecks(1_000);
  });
  const prompt = (await layer(page).locator("[data-review-card]").getAttribute("data-prompt")) ?? "";
  await page.evaluate((card) => {
    (window as unknown as { kataFake: Fake }).kataFake.deleteCard(card);
  }, prompt.split("/")[0] ?? "");
  await type(page, "anything");
  // Skipped while its refusal is still on the way.
  await layer(page).getByRole("button", { name: "Session menu" }).click();
  await page.getByRole("menuitem", { name: "Skip for now" }).click();
  const shown = await front(page);
  const left = await layer(page).locator("[data-left]").textContent();
  await page.waitForTimeout(1_500);
  expect(await front(page)).toBe(shown);
  await expect(layer(page).locator("[data-left]")).toHaveText(left ?? "");
  await expect(layer(page).locator("[data-review-card] [data-back]")).toBeHidden();
});
