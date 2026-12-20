// SPDX-License-Identifier: AGPL-3.0-or-later
// Decks inside decks on Home and the deck page (decisions 112, 113, 117,
// 118 and 122): expanding, the table, the path, Move to, archiving,
// deleting and Recently deleted.
import { expect, test, type Locator, type Page } from "@playwright/test";

interface Fake {
  createDeck(name: string, collection: string | null): Promise<string>;
  deckNamed(name: string): string;
  moveDeck(id: string, parent: string | null, collection: string | null): Promise<void>;
  setArchived(kind: "deck" | "collection", id: string, archived: boolean): Promise<void>;
  slowWrites(ms: number): void;
  deleteTree(id: string): Promise<unknown>;
  failDeleteCounts(fail: boolean): void;
  failWrites(fail: boolean): void;
}

const BREAKPOINT = 760;
const wide = (page: Page) => (page.viewportSize()?.width ?? 0) >= BREAKPOINT;

function home(page: Page): Locator {
  return page.locator("[data-page=home]");
}

function top(page: Page): Locator {
  return page.locator("[data-page]").last();
}

/** The deck named exactly `name`, on the page on top. */
function deck(scope: Locator, name: string): Locator {
  const named = new RegExp(`^${name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}$`);
  return scope.locator("[data-deck]").filter({ has: scope.page().locator("[data-name]", { hasText: named }) });
}

/** "Five due" inside "None due", and "Nine due" inside "Five due": three levels. */
async function nest(page: Page): Promise<void> {
  await page.goto("/?library=stacks");
  await expect(home(page).locator("[data-deck]").first()).toBeVisible();
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    await fake.moveDeck(fake.deckNamed("Five due"), fake.deckNamed("None due"), null);
    await fake.moveDeck(fake.deckNamed("Nine due"), fake.deckNamed("Five due"), null);
    window.dispatchEvent(new Event("focus"));
  });
  await expect(deck(home(page), "Five due")).toHaveCount(0);
}

test("review_due_on_a_deck_of_decks_asks_what_they_have_due", async ({ page }) => {
  // A course holding only topics: nothing of its own, 14 due inside.
  await page.goto("/?library=stacks");
  await expect(home(page).locator("[data-deck]").first()).toBeVisible();
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    const course = await fake.createDeck("Course", null);
    await fake.moveDeck(fake.deckNamed("Five due"), course, null);
    await fake.moveDeck(fake.deckNamed("Nine due"), course, null);
    window.dispatchEvent(new Event("focus"));
  });
  await deck(home(page), "Course").click();
  const page_ = top(page);
  await expect(page_).toHaveAttribute("data-page", "deck");
  await expect(page_.locator("[data-figure=due] b")).toHaveText("14");
  const review = page_.locator("[data-mode=review]");
  await expect(review).toContainText("14 cards");
  // Every practice mode is open: the cards inside can be studied.
  await expect(page_.locator("[data-mode=typed]")).toBeEnabled();
  await review.click();
  await expect(page.locator("[data-review]")).toBeVisible();
  await expect(page.locator("[data-review] [data-review-what]")).toHaveText("Course");
});

test("expanding_a_stack_shows_its_decks_under_it", async ({ page }) => {
  await nest(page);
  const expand = home(page).locator("[data-node] [data-expand]").first();
  await expect(expand).toHaveAccessibleName("None due: 1 deck inside");
  await expect(expand).toHaveAttribute("aria-expanded", "false");
  // Folded, the pile counts what is inside it.
  await expect(deck(home(page), "None due")).toHaveAttribute("data-due", "14");
  await expand.click();
  await expect(expand).toHaveAttribute("aria-expanded", "true");
  const inside = deck(home(page), "Five due");
  await expect(inside).toBeVisible();
  // Each level sits a little further in.
  const outer = await deck(home(page), "None due").locator("[data-name]").boundingBox();
  const inner = await inside.locator("[data-name]").boundingBox();
  expect((inner?.x ?? 0) - (outer?.x ?? 0)).toBeGreaterThan(8);
  await expand.click();
  await expect(inside).toHaveCount(0);
});

test("opening_a_stack_shows_its_level_and_the_way_back", async ({ page }) => {
  await nest(page);
  await deck(home(page), "None due").click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("None due");
  const inside = top(page).locator("[data-decks-inside]");
  await expect(deck(inside, "Five due")).toBeVisible();
  await deck(inside, "Five due").click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("Five due");
  // The path names each level above, and goes back to it.
  const path = top(page).locator("[data-deck-path]");
  await expect(path.getByRole("button")).toHaveText(["Languages", "None due"]);
  await path.getByRole("button", { name: "None due" }).click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("None due");
});

test("a_deck_with_nothing_inside_opens_its_deck_page", async ({ page }) => {
  await nest(page);
  await expect(deck(home(page), "One due").locator("xpath=..").locator("[data-expand]")).toHaveCount(0);
  await deck(home(page), "One due").click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("One due");
  await expect(top(page).locator("[data-decks-inside]")).toHaveCount(0);
});

test("the_table_expands_a_row_to_its_sub_decks", async ({ page }) => {
  await nest(page);
  await home(page).locator("[data-layout=table]").click();
  const table = home(page).locator("[data-deck-table]").first();
  await expect(table).toBeVisible();
  const row = table.locator("[data-row]").filter({ has: page.locator("[data-name]", { hasText: /^None due$/ }) });
  await expect(row).toHaveAttribute("aria-expanded", "false");
  await row.locator("[data-expand]").click();
  await expect(row).toHaveAttribute("aria-expanded", "true");
  const child = table.locator("[data-row]").filter({ has: page.locator("[data-name]", { hasText: /^Five due$/ }) });
  await expect(child).toHaveAttribute("aria-level", "2");
  // Expanded is shared with the piles.
  await home(page).locator("[data-layout=stacks]").click();
  await expect(deck(home(page), "Five due")).toBeVisible();
});

test("the_table_moves_and_opens_rows_with_arrow_keys", async ({ page }) => {
  await nest(page);
  await home(page).locator("[data-layout=table]").click();
  const table = home(page).locator("[data-deck-table]").first();
  const named = (name: string) => table.locator("[data-row]").filter({ has: page.locator("[data-name]", { hasText: new RegExp(`^${name}$`) }) });
  const opener = (name: string) => named(name).locator("button[data-deck]");
  await opener("None due").focus();
  // Right opens a row, then steps into it; Left steps back out, then closes it.
  await page.keyboard.press("ArrowRight");
  await expect(named("None due")).toHaveAttribute("aria-expanded", "true");
  await page.keyboard.press("ArrowRight");
  await expect(opener("Five due")).toBeFocused();
  await page.keyboard.press("ArrowLeft");
  await expect(opener("None due")).toBeFocused();
  await page.keyboard.press("ArrowLeft");
  await expect(named("None due")).toHaveAttribute("aria-expanded", "false");
  // Down and Up go row to row; End and Home to the last and first.
  await page.keyboard.press("ArrowDown");
  await expect(opener("None due")).not.toBeFocused();
  await page.keyboard.press("ArrowUp");
  await expect(opener("None due")).toBeFocused();
  await page.keyboard.press("End");
  await expect(table.locator("[data-row]").last().locator("button[data-deck]")).toBeFocused();
  await page.keyboard.press("Home");
  await expect(table.locator("[data-row]").first().locator("button[data-deck]")).toBeFocused();
});

/** The table's heads in sight, in order. */
function heads(page: Page): Locator {
  return home(page).locator("[data-deck-table]").first().locator("[data-sort-column]:visible");
}

test("the_table_shows_new_cards_beside_due", async ({ page }) => {
  // Decision 168: a deck with only new cards no longer reads as empty.
  await page.goto("/");
  await home(page).locator("[data-layout=table]").click();
  await expect(heads(page)).toHaveText(wide(page) ? ["Deck", "Due", "New", "Mastered"] : ["Deck", "Due", "New"]);
  const row = home(page).locator("[data-row]").filter({ has: page.locator("[data-name]", { hasText: /^Anatomy$/ }) });
  await expect(row.locator("[data-cell=new]")).toHaveText("20");
  // Its head sorts by it, as the sort bar says.
  await home(page).locator("[data-sort-column=new]").first().click();
  await expect(home(page).locator("[data-sort-key]")).toHaveText("New cards");
  await expect(heads(page)).toHaveText(wide(page) ? ["Deck", "Due", "New", "Mastered"] : ["Deck", "Due", "New"]);
  // On a phone another sort's column takes New's place.
  await home(page).getByRole("button", { name: /^Sort by / }).first().click();
  await page.getByRole("menuitemradio", { name: "Mastered" }).click();
  await expect(heads(page)).toHaveText(wide(page) ? ["Deck", "Due", "New", "Mastered"] : ["Deck", "Due", "Mastered"]);
});

test("learn_by_shows_only_once_a_deck_has_a_date", async ({ page }) => {
  await page.goto("/?library=stacks");
  await home(page).locator("[data-layout=table]").click();
  await expect(heads(page).first()).toBeVisible();
  await expect(home(page).locator("[data-sort-column=learnBy]")).toHaveCount(0);
  // Sorted by it with no dates, it stays away too.
  await page.evaluate(() => { localStorage.setItem("kata.home.sort", "learnBy"); });
  await page.reload();
  await expect(heads(page)).toHaveText(wide(page) ? ["Deck", "Due", "New", "Mastered"] : ["Deck", "Due", "New"]);
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake & { setDeckCourse(deck: string | undefined, change: { assessments: string[] }): Promise<void> } }).kataFake;
    await fake.setDeckCourse(fake.deckNamed("Five due"), { assessments: [`${String(new Date().getFullYear() + 1)}-02-10`] });
    window.dispatchEvent(new Event("focus"));
  });
  // In every table, so their columns stay in line.
  const tables = await home(page).locator("[data-deck-table]").count();
  expect(tables).toBeGreaterThan(1);
  await expect(home(page).locator("[data-sort-column=learnBy]")).toHaveCount(tables);
});

test("the_table_s_heads_are_one_size_and_in_line", async ({ page }) => {
  await page.goto("/");
  await home(page).locator("[data-layout=table]").click();
  const table = home(page).locator("[data-deck-table]").first();
  await expect(table).toBeVisible();
  // Sorted by each in turn: the arrow takes room beside the word.
  for (const key of ["due", "new", "cards", "mastered", "studied", "changed", "learnBy", "name"]) {
    await page.evaluate((k) => { localStorage.setItem("kata.home.sort", k); }, key);
    await page.reload();
    await expect(table).toBeVisible();
    await page.evaluate(async () => {
      const fake = (window as unknown as { kataFake: Fake & { setDeckCourse(deck: string | undefined, change: { assessments: string[] }): Promise<void> } }).kataFake;
      const first = document.querySelector("[data-page=home] [data-deck-table] [data-row]")?.getAttribute("data-row") ?? "";
      await fake.setDeckCourse(first, { assessments: [`${String(new Date().getFullYear() + 1)}-02-10`] });
      window.dispatchEvent(new Event("focus"));
    });
    await expect(table.locator(`[data-sort-column=${key}]`)).toBeVisible();
    const drawn = await table.evaluate((el) => {
      const words = (at: Element): DOMRect => {
        const range = document.createRange();
        const walk = document.createTreeWalker(at, NodeFilter.SHOW_TEXT);
        const texts: Node[] = [];
        while (walk.nextNode()) if (walk.currentNode.textContent?.trim()) texts.push(walk.currentNode);
        range.setStart(texts[0] as Node, 0);
        range.setEndAfter(texts.at(-1) as Node);
        return range.getBoundingClientRect();
      };
      const heads = [...el.querySelectorAll("[data-sort-column]")].filter((h) => h.getClientRects().length > 0);
      const row = el.querySelector("[data-row]") as Element;
      return heads.map((h) => {
        const key = h.getAttribute("data-sort-column") ?? "";
        const cell = key === "name" ? row.querySelector("[data-name]") : row.querySelector(`[data-cell=${key}]`);
        const [a, b] = [words(h), words(cell as Element)];
        return { key, size: getComputedStyle(h).fontSize, off: key === "name" ? a.left - b.left : a.right - b.right };
      });
    });
    expect(new Set(drawn.map((d) => d.size)).size).toBe(1);
    for (const d of drawn) expect(Math.abs(d.off), `${d.key}, sorted by ${key}`).toBeLessThanOrEqual(1);
  }
});

test("the_table_leaves_names_their_room", async ({ page }) => {
  // As many columns as fit beside the names, at the text size in use.
  await page.goto("/");
  await expect(home(page).locator("[data-deck]").first()).toBeVisible();
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake & { setDeckCourse(deck: string | undefined, change: { assessments: string[] }): Promise<void> } }).kataFake;
    await fake.setDeckCourse(fake.deckNamed("Anatomy"), { assessments: [`${String(new Date().getFullYear() + 1)}-02-10`] });
    window.dispatchEvent(new Event("focus"));
  });
  await home(page).locator("[data-layout=table]").click();
  const table = home(page).locator("[data-deck-table]").first();
  await expect(table.locator("[data-sort-column]").first()).toBeVisible();
  // 106.25% is an iPhone's own 17 px.
  for (const [width, size, shown, least] of [
    [390, "106.25%", ["Deck", "Due", "New"], 6],
    [390, "150%", ["Deck", "Due"], 6],
    [390, "200%", ["Deck", "Due"], 2],
    [760, "100%", ["Deck", "Due", "New", "Mastered"], 6],
    [1280, "100%", ["Deck", "Due", "New", "Mastered", "Learn by"], 12],
  ] as const) {
    await page.setViewportSize({ width, height: 800 });
    await page.evaluate((s) => {
      document.documentElement.style.fontSize = s;
      window.dispatchEvent(new Event("resize"));
    }, size);
    const at = `${String(width)} px at ${size}`;
    await expect(table.locator("[data-sort-column]"), at).toHaveText([...shown]);
    const drawn = await table.evaluate((el) => {
      const rem = parseFloat(getComputedStyle(document.documentElement).fontSize);
      return { name: (el.querySelector("button[data-deck]")?.getBoundingClientRect().width ?? 0) / rem, cut: el.scrollWidth - el.clientWidth };
    });
    expect(drawn.name, at).toBeGreaterThanOrEqual(least);
    expect(drawn.cut, at).toBeLessThanOrEqual(0);
  }
});

test("a_phone_at_its_own_text_size_keeps_due_beside_the_sorted_column", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  for (const [key, head] of [["mastered", "Mastered"], ["studied", "Last studied"], ["changed", "Last changed"]] as const) {
    await page.goto("/");
    await page.evaluate((k) => {
      localStorage.setItem("kata.home.sort", k);
      localStorage.setItem("kata.home.layout", "table");
    }, key);
    await page.reload();
    await page.evaluate(() => (document.documentElement.style.fontSize = "17px"));
    await expect(heads(page)).toHaveText(["Deck", "Due", head]);
  }
});

test("the_view_choice_stays_after_a_restart", async ({ page }) => {
  await page.goto("/?library=stacks");
  await home(page).locator("[data-layout=table]").click();
  await expect(home(page).locator("[data-deck-table]").first()).toBeVisible();
  await page.reload();
  await expect(home(page).locator("[data-layout=table]")).toHaveAttribute("aria-pressed", "true");
  await expect(home(page).locator("[data-deck-table]").first()).toBeVisible();
});

test("move_to_puts_a_deck_under_another", async ({ page }) => {
  await page.goto("/?library=stacks");
  await deck(home(page), "One due").click();
  await top(page).locator("[data-move-deck]").click();
  const dialog = page.getByRole("dialog", { name: "Move One due" });
  await expect(dialog).toBeVisible();
  await expect(dialog.locator("button[data-pick]", { hasText: /^One due/ })).toBeDisabled();
  await dialog.getByRole("searchbox", { name: "Find a deck" }).fill("none");
  await dialog.locator("[data-pick]", { hasText: /^None due/ }).click();
  await expect(dialog).toHaveCount(0);
  await expect(top(page).locator("[data-deck-path]").getByRole("button")).toHaveText(["Languages", "None due"]);
  // Home shows it where it went, its parent opened to it.
  await page.locator("[data-place=home]").first().click();
  await expect(deck(home(page), "One due")).toBeVisible();
  await expect(home(page).locator("[data-node] [data-expand]").first()).toHaveAttribute("aria-expanded", "true");
});

/** "Parent" holding "A1" to "A8", Home sorted by name, so a ninth deck inside starts hidden. */
async function crowd(page: Page, ninth: boolean): Promise<void> {
  await page.addInitScript(() => {
    localStorage.setItem("kata.home.sort", "name");
  });
  await page.goto("/?library=stacks");
  await expect(home(page).locator("[data-deck]").first()).toBeVisible();
  await page.evaluate(async (ninth) => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    const parent = await fake.createDeck("Parent", null);
    for (let i = 1; i <= 8; i += 1) await fake.moveDeck(await fake.createDeck(`A${String(i)}`, null), parent, null);
    if (ninth) await fake.moveDeck(fake.deckNamed("One due"), parent, null);
    window.dispatchEvent(new Event("focus"));
  }, ninth);
  await expect(deck(home(page), "A1")).toHaveCount(0);
}

test("a_deck_moved_past_a_levels_first_eight_still_shows", async ({ page }) => {
  await crowd(page, false);
  await deck(home(page), "One due").click();
  await top(page).locator("[data-move-deck]").click();
  const dialog = page.getByRole("dialog", { name: "Move One due" });
  await dialog.getByRole("searchbox", { name: "Find a deck" }).fill("Parent");
  await dialog.locator("[data-pick]", { hasText: /^Parent/ }).click();
  await expect(dialog).toHaveCount(0);
  await page.locator("[data-place=home]").first().click();
  await expect(deck(home(page), "A8")).toBeVisible();
  await expect(deck(home(page), "One due")).toBeVisible();
});

test("a_deck_moved_under_a_parent_past_its_levels_first_eight_still_shows", async ({ page }) => {
  await crowd(page, false);
  // "Zed" is the ninth deck in "Parent", hidden behind Show more.
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    await fake.moveDeck(await fake.createDeck("Zed", null), fake.deckNamed("Parent"), null);
    window.dispatchEvent(new Event("focus"));
  });
  await deck(home(page), "One due").click();
  await top(page).locator("[data-move-deck]").click();
  const dialog = page.getByRole("dialog", { name: "Move One due" });
  await dialog.getByRole("searchbox", { name: "Find a deck" }).fill("Zed");
  await dialog.locator("[data-pick]", { hasText: /^Zed/ }).click();
  await expect(dialog).toHaveCount(0);
  await page.locator("[data-place=home]").first().click();
  await expect(deck(home(page), "Zed")).toBeVisible();
  await expect(deck(home(page), "One due")).toBeVisible();
});

test("show_more_moves_focus_to_the_first_deck_it_shows", async ({ page }) => {
  await crowd(page, true);
  await home(page).getByRole("button", { name: "Parent: 9 decks inside" }).click();
  const more = home(page).getByRole("button", { name: "Show 1 more in Parent" });
  await more.focus();
  await page.keyboard.press("Enter");
  await expect(more).toHaveCount(0);
  await expect(deck(home(page), "One due")).toBeFocused();
});

test("move_to_keeps_cancel_inside_the_dialog_with_a_long_list", async ({ page }) => {
  await page.goto("/?library=wide");
  await home(page).locator("[data-deck]").first().click();
  await top(page).locator("[data-move-deck]").click();
  const dialog = page.locator("dialog[data-move-dialog]");
  await expect(dialog.locator("[data-pick]").nth(100)).toBeAttached();
  const cancel = dialog.getByRole("button", { name: "Cancel" });
  await expect(cancel).toBeInViewport({ ratio: 1 });
  const [box, inner] = [await dialog.boundingBox(), await cancel.boundingBox()];
  expect(inner !== null && box !== null && inner.y + inner.height <= box.y + box.height).toBe(true);
});

test("move_to_keeps_cancel_inside_the_dialog_with_a_long_list_and_a_problem_shown", async ({ page }) => {
  await page.goto("/?library=wide");
  const first = home(page).locator("[data-deck]").first();
  const moving = await first.getAttribute("data-deck");
  await first.click();
  await top(page).locator("[data-move-deck]").click();
  const dialog = page.locator("dialog[data-move-dialog]");
  const picks = dialog.locator("[data-pick]:not([disabled])");
  await expect(picks.nth(100)).toBeAttached();
  // Deleted meanwhile, as on another device: the move is refused and says so.
  await page.evaluate(async (id) => {
    await (window as unknown as { kataFake: Fake }).kataFake.deleteTree(id ?? "");
  }, moving);
  await picks.nth(1).click();
  await expect(dialog.getByRole("alert")).toHaveText("That deck has been deleted, perhaps on another device.");
  const cancel = dialog.getByRole("button", { name: "Cancel" });
  await expect(cancel).toBeInViewport({ ratio: 1 });
  const inside = async (what: typeof cancel) => {
    const [box, inner] = [await dialog.boundingBox(), await what.boundingBox()];
    return inner !== null && box !== null && inner.y >= box.y && inner.y + inner.height <= box.y + box.height;
  };
  expect(await inside(cancel)).toBe(true);
  // The list scrolls within the dialog: its last place can be brought into view there.
  const last = picks.last();
  await last.scrollIntoViewIfNeeded();
  // A fraction of a pixel can fall to rounding at the end of the scroll.
  await expect(last).toBeInViewport({ ratio: 0.95 });
  expect(await inside(last)).toBe(true);
  expect(await inside(cancel)).toBe(true);
});

test("archiving_a_deck_put_back_with_its_place_goes_back_from_it", async ({ page }) => {
  await nest(page);
  await deck(home(page), "None due").click();
  await deck(top(page), "Five due").click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("Five due");
  // To You and back: Home's pages are put back all at once.
  await page.locator("[data-place=you]").first().click();
  await expect(top(page)).toHaveAttribute("data-page", "you");
  await top(page).getByRole("button", { name: "Back", exact: true }).click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("Five due");
  await top(page).getByRole("button", { name: "Back", exact: true }).click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("None due");
  await top(page).locator("[data-archive-deck]").click();
  await page.getByRole("dialog", { name: "Archive None due?" }).getByRole("button", { name: "Archive" }).click();
  await expect(top(page)).toHaveAttribute("data-page", "home");
});

test("a_collection_archive_closed_by_the_browser_while_saving_still_finishes_and_goes_back", async ({ page }) => {
  await page.goto("/");
  await expect(home(page).locator("[data-deck]").first()).toBeVisible();
  await page.locator("[data-place=browse]").first().click();
  await top(page).locator("[data-collection]", { hasText: "Languages" }).click();
  await expect(top(page)).toHaveAttribute("data-page", "collection");
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.slowWrites(1_500));
  await top(page).locator("[data-archive-collection]").click();
  const ask = page.getByRole("dialog", { name: "Archive Languages?" });
  await ask.getByRole("button", { name: "Archive", exact: true }).click();
  await page.evaluate(() => document.querySelector<HTMLDialogElement>("dialog[data-ask]")?.close());
  await expect(ask).toBeVisible();
  await expect(ask).toHaveCount(0, { timeout: 10_000 });
  await expect(top(page)).not.toHaveAttribute("data-page", "collection");
  await expect(top(page).locator("[data-collection]", { hasText: "Languages" })).toHaveCount(0);
});

test("an_archive_waiting_on_the_core_keeps_its_question_open", async ({ page }) => {
  await page.goto("/?library=stacks");
  await deck(home(page), "One due").click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("One due");
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.slowWrites(1_500));
  await top(page).locator("[data-archive-deck]").click();
  const ask = page.getByRole("dialog", { name: "Archive One due?" });
  await ask.getByRole("button", { name: "Archive" }).click();
  await expect(ask.getByRole("button", { name: "Cancel" })).toBeDisabled();
  await page.keyboard.press("Escape");
  await expect(ask).toBeVisible();
  await expect(ask).toHaveCount(0, { timeout: 10_000 });
  await expect(top(page)).toHaveAttribute("data-page", "home");
});

test("a_question_closed_by_the_browser_while_saving_opens_again_to_show_a_failure", async ({ page }) => {
  await page.goto("/?library=stacks");
  await deck(home(page), "One due").click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("One due");
  await page.evaluate(() => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    fake.slowWrites(1_500);
    fake.failWrites(true);
  });
  await top(page).locator("[data-archive-deck]").click();
  const ask = page.getByRole("dialog", { name: "Archive One due?" });
  await ask.getByRole("button", { name: "Archive" }).click();
  // As Chromium does on a second Escape: closed whatever the cancel event says.
  await page.evaluate(() => document.querySelector<HTMLDialogElement>("dialog[data-ask]")?.close());
  await expect(ask.getByRole("alert")).toHaveText("Kata couldn't do that. Try again.", { timeout: 10_000 });
  await expect(ask).toBeVisible();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("One due");
});

test("a_failure_that_lands_before_the_browsers_close_still_shows", async ({ page }) => {
  await page.goto("/?library=stacks");
  await deck(home(page), "One due").click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("One due");
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.failWrites(true));
  await top(page).locator("[data-archive-deck]").click();
  const ask = page.getByRole("dialog", { name: "Archive One due?" });
  await expect(ask).toBeVisible();
  // Answered and closed by the browser in one go: the write fails before the close event runs.
  await page.evaluate(() => {
    const dialog = document.querySelector<HTMLDialogElement>("dialog[data-ask]");
    [...(dialog?.querySelectorAll("button") ?? [])].find((b) => b.textContent === "Archive")?.click();
    dialog?.close();
  });
  await expect(ask.getByRole("alert")).toHaveText("Kata couldn't do that. Try again.");
  await expect(ask).toBeVisible();
});

test("an_archive_closed_by_the_browser_while_saving_still_finishes_and_goes_back", async ({ page }) => {
  await page.goto("/?library=stacks");
  await deck(home(page), "One due").click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("One due");
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.slowWrites(1_500));
  await top(page).locator("[data-archive-deck]").click();
  const ask = page.getByRole("dialog", { name: "Archive One due?" });
  await ask.getByRole("button", { name: "Archive" }).click();
  await page.evaluate(() => document.querySelector<HTMLDialogElement>("dialog[data-ask]")?.close());
  await expect(ask).toBeVisible();
  await expect(ask).toHaveCount(0, { timeout: 10_000 });
  await expect(top(page)).toHaveAttribute("data-page", "home");
  await expect(deck(home(page), "One due")).toHaveCount(0);
});

test("an_archived_deck_leaves_home_and_restore_brings_it_back", async ({ page }) => {
  await nest(page);
  await deck(home(page), "None due").click();
  await top(page).locator("[data-archive-deck]").click();
  const ask = page.getByRole("dialog", { name: "Archive None due?" });
  await expect(ask).toContainText("Its 2 decks inside and 150 cards are kept");
  await ask.getByRole("button", { name: "Archive" }).click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("Home");
  await expect(deck(home(page), "None due")).toHaveCount(0);
  await openKept(page, "archived");
  const row = top(page).locator("[data-kept-row]").filter({ hasText: "None due" });
  await expect(row).toContainText("2 decks inside, 150 cards");
  await row.getByRole("button", { name: "Restore None due" }).click();
  await expect(row).toHaveCount(0);
  await expect(top(page)).toContainText("Nothing archived.");
  await page.locator("[data-place=home]").first().click();
  await expect(deck(home(page), "None due")).toBeVisible();
});

test("deleting_a_parent_says_what_goes_with_it", async ({ page }) => {
  await nest(page);
  await deck(home(page), "None due").click();
  await top(page).locator("[data-delete-deck]").click();
  const ask = page.getByRole("dialog", { name: "Delete None due and everything in it?" });
  await expect(ask).toContainText("2 decks inside, 150 cards and their history. It stays in Recently deleted for 30 days. To keep a deck inside, move it out first.");
  await expect(ask.getByRole("button", { name: "Archive instead" })).toBeVisible();
  await ask.getByRole("button", { name: "Cancel" }).click();
  await expect(ask).toHaveCount(0);
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("None due");
});

test("delete_waits_for_a_count_it_can_trust", async ({ page }) => {
  await nest(page);
  await deck(home(page), "None due").click();
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.failDeleteCounts(true));
  await top(page).locator("[data-delete-deck]").click();
  await expect(top(page).getByRole("alert")).toHaveText("Kata couldn't count what deleting None due takes, so it hasn't asked. Try again.");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.failDeleteCounts(false));
  await top(page).locator("[data-delete-deck]").click();
  await expect(page.getByRole("dialog", { name: "Delete None due and everything in it?" })).toContainText("2 decks inside, 150 cards");
  await expect(top(page).getByRole("alert")).toHaveCount(0);
});

test("deleting_counts_archived_decks_inside_too", async ({ page }) => {
  await nest(page);
  // "Nine due", three levels down, is archived: Home leaves it out, but Delete takes it.
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    await fake.setArchived("deck", fake.deckNamed("Nine due"), true);
    window.dispatchEvent(new Event("focus"));
  });
  await deck(home(page), "None due").click();
  await expect(top(page).locator("[data-figure=cards] b")).toHaveText("100");
  await top(page).locator("[data-delete-deck]").click();
  const ask = page.getByRole("dialog", { name: "Delete None due and everything in it?" });
  await expect(ask).toContainText("2 decks inside, 150 cards and their history.");
});

test("all_counts_the_cards_its_list_shows_archived_decks_inside_too", async ({ page }) => {
  await nest(page);
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    await fake.setArchived("deck", fake.deckNamed("Nine due"), true);
    window.dispatchEvent(new Event("focus"));
  });
  await deck(home(page), "None due").click();
  // Studying leaves the archived deck out; the list, like Browse, shows its cards.
  await expect(top(page).locator("[data-figure=cards] b")).toHaveText("100");
  await expect(top(page).locator("[data-scope=all]")).toHaveText("All 150");
  await expect(top(page).locator(".row-head", { has: page.getByRole("heading", { name: "Cards", exact: true }) }).locator("span")).toHaveText("150");
});

test("a_deck_inside_another_moves_with_it_not_from_its_settings", async ({ page }) => {
  await nest(page);
  await deck(home(page), "None due").click();
  await deck(top(page), "Five due").click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("Five due");
  await top(page).locator("[data-deck-settings]").click();
  await expect(top(page)).toHaveAttribute("data-page", "deck-settings");
  // Its collection is its top deck's (decision 116): no picker to pull it out.
  await expect(top(page).getByRole("radio")).toHaveCount(0);
  await expect(top(page).locator("[data-collection-from]")).toHaveText("Inside None due, so it's in that deck's collection. Use Move to on the deck to move it.");
});

test("recently_deleted_lists_a_delete_and_restore_brings_it_all_back", async ({ page }) => {
  await nest(page);
  await deck(home(page), "None due").click();
  await top(page).locator("[data-delete-deck]").click();
  await page.getByRole("dialog").getByRole("button", { name: "Delete", exact: true }).click();
  await expect(deck(home(page), "None due")).toHaveCount(0);
  await openKept(page, "deleted");
  const row = top(page).locator("[data-kept-row]").filter({ hasText: "None due" });
  await expect(row).toContainText("Deck. 2 decks inside, 150 cards. Deleted today, kept 30 more days");
  await expect(row.getByRole("button", { name: "Restore None due" })).toHaveAccessibleDescription(/^Deck\. 2 decks inside, 150 cards\. /);
  await row.getByRole("button", { name: "Restore None due" }).click();
  await expect(row).toHaveCount(0);
  await page.locator("[data-place=home]").first().click();
  await home(page).locator("[data-expand]").first().click();
  await expect(deck(home(page), "Five due")).toBeVisible();
});

test("archived_and_recently_deleted_sit_at_the_sidebar_s_foot_and_under_you_on_a_phone", async ({ page }) => {
  await page.goto("/");
  for (const [kind, title] of [["archived", "Archived"], ["deleted", "Recently deleted"]] as const) {
    await openKept(page, kind);
    await expect(top(page).getByRole("heading", { level: 1 })).toHaveText(title);
    await page.locator("[data-place=home]").first().click();
  }
  if (wide(page)) {
    await expect(page.locator("[data-sidebar] .foot [data-page-link]")).toHaveText(["Import", "Archived", "Recently deleted", "Connections"]);
  } else {
    await page.locator("[data-place=you]").first().click();
    await expect(top(page).getByRole("region", { name: "Library" }).locator("[data-page-link]")).toHaveText(["Import", "Archived", "Recently deleted", "Connections"]);
  }
});

test("recently_deleted_says_how_long_a_delete_is_listed", async ({ page }) => {
  await page.goto("/");
  await openKept(page, "deleted");
  // Decision 122: after 30 days a delete leaves the list; nothing promises more.
  await expect(top(page)).toContainText("Each delete is listed here for 30 days.");
  await expect(top(page)).not.toContainText("gone for good");
});

test("restoring_a_row_moves_focus_to_the_next_rows_restore", async ({ page }) => {
  await page.goto("/?library=stacks");
  await expect(home(page).locator("[data-deck]").first()).toBeVisible();
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    await fake.deleteTree(fake.deckNamed("One due"));
    await fake.deleteTree(fake.deckNamed("Five due"));
    window.dispatchEvent(new Event("focus"));
  });
  await openKept(page, "deleted");
  const restores = top(page).locator("[data-restore]");
  await expect(restores).toHaveCount(2);
  const second = await restores.nth(1).getAttribute("aria-label");
  await restores.first().focus();
  await page.keyboard.press("Enter");
  await expect(restores).toHaveCount(1);
  await expect(top(page).getByRole("button", { name: second ?? "" })).toBeFocused();
});

/** Archived or Recently deleted: from the sidebar's foot on the Mac, from You on a phone. */
async function openKept(page: Page, kind: "archived" | "deleted"): Promise<void> {
  if (!wide(page)) await page.locator("[data-place=you]").first().click();
  await page.locator(`[data-page-link=${kind}]`).first().click();
}

test("a_deck_archived_elsewhere_says_so_on_its_page_and_restores", async ({ page }) => {
  await nest(page);
  await deck(home(page), "One due").click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("One due");
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    await fake.setArchived("deck", fake.deckNamed("One due"), true);
    window.dispatchEvent(new Event("focus"));
  });
  const banner = top(page).locator("[data-archived-banner]");
  await expect(banner).toContainText("Archived: not offered for review");
  await banner.getByRole("button", { name: "Restore" }).click();
  await expect(banner).toHaveCount(0);
  await page.locator("[data-place=home]").first().click();
  await expect(deck(home(page), "One due")).toBeVisible();
});

test("a_restore_that_fails_says_so_and_can_be_tried_again", async ({ page }) => {
  await nest(page);
  await deck(home(page), "One due").click();
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    await fake.setArchived("deck", fake.deckNamed("One due"), true);
    fake.failWrites(true);
    window.dispatchEvent(new Event("focus"));
  });
  const banner = top(page).locator("[data-archived-banner]");
  await banner.getByRole("button", { name: "Restore" }).click();
  await expect(top(page).getByRole("alert")).toHaveText("Kata couldn't restore it. Try again.");
  await expect(banner).toBeVisible();
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.failWrites(false));
  await banner.getByRole("button", { name: "Restore" }).click();
  await expect(banner).toHaveCount(0);
  await expect(top(page).getByRole("alert")).toHaveCount(0);
});

test("a_deck_inside_an_archived_one_says_why_it_is_hidden", async ({ page }) => {
  await nest(page);
  await deck(home(page), "None due").click();
  await deck(top(page), "Five due").click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("Five due");
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    await fake.setArchived("deck", fake.deckNamed("None due"), true);
    window.dispatchEvent(new Event("focus"));
  });
  const banner = top(page).locator("[data-archived-banner]");
  await expect(banner).toContainText("Inside something archived: not offered for review");
  await expect(banner.getByRole("button")).toHaveCount(0);
});

test("a_deck_of_decks_lists_all_its_cards_or_its_own", async ({ page }) => {
  await nest(page);
  await deck(home(page), "None due").click();
  const scope = top(page).getByRole("group", { name: "Which cards" });
  const all = scope.getByRole("button", { name: "Everything inside None due, 150 cards" });
  const own = scope.getByRole("button", { name: "None due only, 50 cards" });
  await expect(all).toHaveAttribute("aria-pressed", "true");
  await expect(all).toHaveText("All 150");
  await own.click();
  await expect(own).toHaveAttribute("aria-pressed", "true");
  await expect(top(page).locator("[data-card-list] [data-card]").first()).toContainText("None due");
  const decks = await top(page).locator("[data-card-list] [data-front]").allTextContents();
  expect(decks.length).toBeGreaterThan(0);
  expect(decks.every((front) => front.includes("None due"))).toBe(true);
});

test("browse_names_an_archived_decks_cards_as_archived", async ({ page }) => {
  await page.goto("/?library=stacks");
  await expect(home(page).locator("[data-deck]").first()).toBeVisible();
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    await fake.setArchived("deck", fake.deckNamed("None due"), true);
    window.dispatchEvent(new Event("focus"));
  });
  await page.locator("[data-place=browse]").first().click();
  await top(page).getByRole("searchbox").fill("None due");
  const row = top(page).locator("[data-card-list] [data-card]").first();
  await expect(row.locator("[data-row-deck]")).toHaveText("None due (archived)");
});

test("archiving_a_collection_takes_it_off_home_until_restored", async ({ page }) => {
  await page.goto("/");
  await expect(home(page).locator("[data-deck]").first()).toBeVisible();
  await page.locator("[data-place=browse]").first().click();
  await top(page).locator("[data-collection]", { hasText: "Languages" }).click();
  await expect(top(page)).toHaveAttribute("data-page", "collection");
  await top(page).locator("[data-archive-collection]").click();
  const ask = page.getByRole("dialog", { name: "Archive Languages?" });
  await ask.getByRole("button", { name: "Archive", exact: true }).click();
  await page.locator("[data-place=home]").first().click();
  await expect(home(page).getByRole("heading", { name: "Languages" })).toHaveCount(0);
  await openKept(page, "archived");
  const row = top(page).locator("[data-kept-row]", { hasText: "Languages" });
  await row.getByRole("button", { name: /Restore/ }).click();
  await page.locator("[data-place=home]").first().click();
  await expect(home(page).getByRole("heading", { name: "Languages" })).toBeVisible();
});
