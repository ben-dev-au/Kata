// SPDX-License-Identifier: AGPL-3.0-or-later
// The import page's other two views: the file's own types with their fields,
// and the cards that lack something, settled one by one or together.
import { expect, test, type Locator, type Page } from "@playwright/test";
import { choose, openImport, row, setBy, top } from "./open-import";
import { setTextSize } from "./text-size";

const go = (page: Page) => top(page).locator("[data-import-go]");
const card = (page: Page) => top(page).locator("[data-check-note]");
const tab = (page: Page, name: string) => top(page).locator(`[data-tab=${name}]`);
const line = (page: Page, key: string) => top(page).locator(`[data-check-row="anki:gap-${key}"]`);
const isPhone = (page: Page) => (page.viewportSize()?.width ?? 0) < 700;

async function openChecks(page: Page, file = "gaps.apkg"): Promise<void> {
  await openImport(page);
  await choose(page, file);
  await tab(page, "check").click();
  await expect(line(page, "back")).toBeVisible();
}

/** Picks a line of a type's menu. */
async function pick(page: Page, name: string, option: string): Promise<void> {
  await top(page).locator(`[data-pick=${name}]`).click();
  await page.locator(`[data-row-menu=type-${name}] [data-option="${option}"]`).click();
}

/** What stays out and what comes in, which make up the file. */
async function expectSum(page: Page, out: number, cards: number): Promise<void> {
  await expect(go(page)).toHaveText(`Import ${String(cards)} cards`);
  await expect(top(page).locator("[data-staying-out]")).toHaveText(String(out));
  expect(out + cards).toBe(41);
}

/** The words after a card is settled: in the bar, or over the card on a phone. */
const settled = (page: Page): Locator => top(page).locator("[data-settled]:visible");

test("a_file_with_nothing_to_check_has_no_tab_for_it", async ({ page }) => {
  await openImport(page);
  await choose(page, "made-up anatomy.apkg");
  await expect(tab(page, "types")).toBeVisible();
  await expect(tab(page, "check")).toHaveCount(0);
});

test("each_card_that_lacks_something_is_listed_and_settled_one_at_a_time", async ({ page }) => {
  await openChecks(page);
  await expect(tab(page, "check")).toContainText("16");
  await line(page, "word-3").click();
  await expect(top(page).getByRole("heading", { name: "Choose the back" })).toBeVisible();
  await expect(card(page).locator("[data-keep]")).toBeDisabled();
  await card(page).locator("[data-use]", { hasText: "Meaning" }).click();
  await card(page).locator("[data-keep]").click();
  // On to the next, with the way back at hand.
  await expect(card(page)).toHaveAttribute("data-check-note", "anki:gap-word-4");
  await expect(settled(page)).toContainText("word 4 kept");
  await card(page).locator("[data-leave]").click();
  await expect(card(page)).toHaveAttribute("data-check-note", "anki:gap-word-5");
  await expect(settled(page)).toContainText("word 5 left out");
  if (isPhone(page)) await top(page).locator("[data-check-list]").click();
  await expect(line(page, "word-3")).toContainText("Kept");
  await expect(line(page, "word-4")).toContainText("Left out");
  await expect(tab(page, "check")).toContainText("14");
  await expectSum(page, 16, 25);
});

test("a_card_settled_goes_back_to_be_asked_about", async ({ page }) => {
  await openChecks(page);
  await line(page, "word-3").click();
  await card(page).locator("[data-leave]").click();
  await settled(page).locator("[data-undo]").click();
  await expect(card(page)).toHaveAttribute("data-check-note", "anki:gap-word-3");
  await expect(card(page)).toHaveAttribute("data-stands", "asks");
  await expect(settled(page)).toHaveCount(0);
  // And again later, from the card itself.
  await card(page).locator("[data-leave]").click();
  await expect(card(page)).toHaveAttribute("data-check-note", "anki:gap-word-4");
  if (isPhone(page)) await top(page).locator("[data-check-list]").click();
  await line(page, "word-3").click();
  await expect(top(page).getByRole("heading", { name: "Left out", exact: true })).toBeVisible();
  await card(page).locator("[data-undo-one]").click();
  await expect(card(page)).toHaveAttribute("data-stands", "asks");
  await expect(tab(page, "check")).toContainText("16");
});

test("one_field_settles_all_that_have_something_in_it", async ({ page }) => {
  await openChecks(page);
  await line(page, "word-3").click();
  await card(page).locator("[data-use]", { hasText: "Meaning" }).click();
  await expect(card(page).locator("[data-keep-all]")).toHaveText("Use Meaning (11)");
  await card(page).locator("[data-keep-all]").click();
  await expect(settled(page)).toContainText("11 cards kept");
  // The last has nothing there: it is still to settle.
  await expect(card(page)).toHaveAttribute("data-check-note", "anki:gap-word-11");
  await expect(card(page)).toHaveAttribute("data-stands", "asks");
  if (isPhone(page)) await top(page).locator("[data-check-list]").click();
  await expectSum(page, 6, 35);
  await line(page, "word-3").click();
  await card(page).locator("[data-undo-all]").click();
  await expect(card(page)).toHaveAttribute("data-stands", "asks");
  await expect(tab(page, "check")).toContainText("16");
});

test("words_of_ones_own_stand_in_for_a_side_with_nothing_for_it", async ({ page }) => {
  await openChecks(page);
  await line(page, "back").click();
  await expect(top(page).getByRole("heading", { name: "Write the back" })).toBeVisible();
  await card(page).locator("[data-own-words]").fill("Made-up answer");
  await card(page).locator("[data-keep]").click();
  await expect(settled(page)).toContainText("kept");
  if (isPhone(page)) await top(page).locator("[data-check-list]").click();
  await line(page, "back").click();
  await expect(card(page).locator("[data-card-face]")).toContainText("Made-up answer");
});

test("a_picture_with_its_hidden_parts_lost_is_kept_whole_or_left_out", async ({ page }) => {
  await openChecks(page);
  await line(page, "picture-0").click();
  await expect(top(page).getByRole("heading", { name: "Whole picture shows" })).toBeVisible();
  await expect(card(page)).toContainText("Kata can't tell which parts Anki hid.");
  await card(page).locator("[data-keep-all]").click();
  await expect(settled(page)).toContainText("2 cards kept");
  if (isPhone(page)) await top(page).locator("[data-check-list]").click();
  await expect(top(page).locator("[data-check-group^=imageOcclusion]")).toContainText("All settled");
});

test("a_long_list_shows_more_and_the_next_to_settle_is_found_past_its_end", async ({ page }) => {
  await openChecks(page, "large gaps.apkg");
  const words = top(page).locator('[data-check-row^="anki:gap-word-"]');
  await expect(words).toHaveCount(8);
  await line(page, "word-7").click();
  await card(page).locator("[data-leave]").click();
  await expect(card(page)).toHaveAttribute("data-check-note", "anki:gap-word-8");
  if (isPhone(page)) await top(page).locator("[data-check-list]").click();
  await expect(words).toHaveCount(60);
});

test("a_tab_with_all_settled_stays_with_a_tick", async ({ page }) => {
  await openChecks(page);
  for (const key of ["back", "front", "picture-0", "word-1"]) {
    const list = top(page).locator("[data-check-list]");
    if (await list.isVisible()) await list.click();
    await line(page, key).click();
    const all = card(page).locator("[data-leave-all]");
    if ((await all.count()) > 0) await all.click();
    else await card(page).locator("[data-leave]").click();
    await expect(settled(page).or(tab(page, "check").getByText("all settled"))).not.toHaveCount(0);
  }
  await expect(tab(page, "check")).toContainText("all settled");
  await tab(page, "decks").click();
  await tab(page, "check").click();
  await expect(line(page, "back")).toContainText("Left out");
});

test("a_card_to_check_says_so_in_its_row_and_opens_from_there", async ({ page }) => {
  await openImport(page);
  await choose(page, "gaps.apkg");
  await row(page, "Made-up anatomy/Bones").locator("[data-open-deck]").click();
  const flag = top(page).locator('[data-check-card]', { hasText: "No front" });
  await flag.click();
  await expect(card(page)).toHaveAttribute("data-check-note", "anki:gap-front");
  await expect(top(page).getByRole("heading", { name: "Write the front" })).toBeVisible();
});

test("a_deck_says_how_many_of_its_cards_are_to_check_and_leads_to_the_first", async ({ page }) => {
  await openImport(page);
  await choose(page, "gaps split.apkg");
  const count = (path: string) => row(page, path).locator("[data-check-deck]");
  await expect(tab(page, "check")).toContainText("16");
  // Said of a deck with those inside it, closed or open; the tab says it for everything.
  await expect(count("Made-up anatomy")).toHaveText("16 to check");
  await expect(count("Made-up anatomy/Bones")).toHaveText("10 to check");
  await expect(count("Made-up anatomy/Muscles")).toHaveText("6 to check");
  await expect(count("")).toHaveCount(0);
  await count("Made-up anatomy/Muscles").click();
  await expect(card(page)).toHaveAttribute("data-check-note", "anki:gap-word-1");
  await expect(top(page).locator("[data-section=check-card] h3")).toBeFocused();
  await card(page).locator("[data-leave]").click();
  await expect(tab(page, "check")).toContainText("15");
  // The rest of that deck's come next, though another's is next in the list.
  await expect(card(page)).toHaveAttribute("data-check-note", "anki:gap-word-3");
  await card(page).locator("[data-leave]").click();
  await expect(card(page)).toHaveAttribute("data-check-note", "anki:gap-word-5");
  if (isPhone(page)) await top(page).locator("[data-check-list]").click();
  await tab(page, "decks").click();
  await expect(count("Made-up anatomy")).toHaveText("14 to check");
  await expect(count("Made-up anatomy/Muscles")).toHaveText("4 to check");
  // A deck left out has nothing to check.
  await row(page, "Made-up anatomy/Bones").locator("[data-tick-row]").click();
  await expect(count("Made-up anatomy/Bones")).toHaveCount(0);
  await expect(count("Made-up anatomy")).toHaveText("4 to check");
});

test("a_decks_name_keeps_its_room_beside_the_count_to_check", async ({ page }) => {
  if (!isPhone(page)) await page.setViewportSize({ width: 900, height: 860 });
  await openImport(page);
  await choose(page, "gaps split.apkg");
  const at = row(page, "Made-up anatomy");
  await expect(at.locator("[data-check-deck]")).toBeVisible();
  const { name, off } = await at.evaluate((e) => {
    const middle = (of: string) => ((b) => (b === undefined ? NaN : b.top + b.height / 2))(e.querySelector(of)?.getBoundingClientRect());
    return { name: e.querySelector("[data-open-deck] b")?.getBoundingClientRect().width ?? 0, off: ["[data-tick-row]", "[data-cell=collection]"].map((of) => Math.abs(middle(of) - middle("[data-open-deck] b"))) };
  });
  expect(name).toBeGreaterThan(80);
  // The rest of the row lines up with the name, not with the count under it.
  for (const by of off) expect(by).toBeLessThan(2);
});

test("a_count_to_check_starts_under_its_decks_name_and_stays_in_its_column", async ({ page }) => {
  await page.setViewportSize(isPhone(page) ? { width: 320, height: 640 } : { width: 900, height: 860 });
  await openImport(page);
  await choose(page, "gaps split.apkg");
  const counts = top(page).locator("[data-check-deck]");
  await expect(counts).toHaveCount(3);
  for (const count of await counts.all()) {
    const { under, before, room } = await count.evaluate((e) => {
      const [pill, name, cell] = [e.querySelector("span"), e.parentElement?.querySelector("b"), e.closest(".name")].map((of) => of?.getBoundingClientRect() ?? new DOMRect());
      return { under: (pill?.top ?? 0) >= (name?.bottom ?? 0), before: (pill?.left ?? 0) - (name?.left ?? 0), room: (cell?.right ?? 0) - (pill?.right ?? 0) };
    });
    // Where there's no room for that it starts further back.
    if (under) expect(isPhone(page) ? Math.max(0, before) : Math.abs(before)).toBeLessThan(2);
    expect(room).toBeGreaterThanOrEqual(2);
  }
});

test("a_phones_table_goes_back_to_the_names_at_large_text", async ({ page }) => {
  test.skip(!isPhone(page), "A phone's table.");
  await openImport(page);
  await choose(page, "gaps split.apkg");
  await setTextSize(page, "200%");
  const deck = row(page, "Made-up anatomy");
  await deck.locator("[data-cell=kind]").scrollIntoViewIfNeeded();
  await deck.evaluate((e) => e.closest(".scroll")?.scrollTo(0, 0));
  await page.waitForTimeout(300);
  await expect(deck.locator("[data-open-deck]")).toBeInViewport({ ratio: 0.9 });
  const count = deck.locator("[data-check-deck]");
  expect(await count.evaluate((e) => e.getBoundingClientRect().right - (e.closest(".name")?.getBoundingClientRect().right ?? 0))).toBeLessThanOrEqual(0);
});

test("a_types_fields_are_set_and_its_cards_shown_by_them", async ({ page }) => {
  await openImport(page);
  await choose(page, "gaps.apkg");
  await tab(page, "types").click();
  await pick(page, "which", "5");
  await expect(top(page).locator("[data-pick=back]")).toHaveText("Choose a field");
  const preview = top(page).locator("[data-section=preview]");
  await expect(preview).toContainText("word 1");
  await expect(preview).toContainText("Nothing on the back yet");
  await top(page).locator("[data-pick=back]").click();
  await page.locator("[data-row-menu=type-back]").getByRole("checkbox", { name: "Meaning" }).check();
  await page.keyboard.press("Escape");
  await expect(top(page).locator("[data-pick=back]")).toHaveText("Meaning");
  await expect(preview).toContainText("meaning 1");
  await expect(preview).not.toContainText("Nothing on the back yet");
  await expectSum(page, 6, 35);
  // Pressing another of its cards shows that one.
  const cards = top(page).locator("[data-section=type-cards]");
  await expect(cards.getByRole("columnheader", { name: "Meaning Back" })).toHaveCount(1);
  await cards.locator('[data-note="anki:gap-word-2"] button').click();
  await expect(preview).toContainText("meaning 3");
  await expect(preview).toBeInViewport();
});

test("a_type_left_out_stays_out_but_for_a_card_ticked_by_itself", async ({ page }) => {
  await openImport(page);
  await choose(page, "gaps.apkg");
  await tab(page, "types").click();
  await pick(page, "which", "1");
  await pick(page, "kind", "out");
  await expect(top(page).locator("[data-pick=kind]")).toHaveText("Left out");
  // And back to how the file had it.
  await pick(page, "kind", "usual");
  await expect(go(page)).toHaveText("Import 24 cards");
  await pick(page, "kind", "out");
  const left = Number((await go(page).textContent())?.replace(/\D/g, ""));
  expect(left).toBeLessThan(24);
  await tab(page, "decks").click();
  await row(page, "Made-up anatomy/Bones").locator("[data-open-deck]").click();
  const first = top(page).locator("[data-card-row]").first().locator("[data-tick-row]");
  await expect(first).not.toBeChecked();
  await first.click();
  await expect(first).toBeChecked();
  await expect(go(page)).toHaveText(`Import ${String(left + 1)} cards`);
});

test("a_decks_type_menu_leads_to_its_types_fields", async ({ page }) => {
  await openImport(page);
  await choose(page, "gaps.apkg");
  await setBy(page, row(page, "Made-up anatomy/Bones"), "kind", "type-5");
  await expect(top(page).locator("[data-pick=which]")).toHaveText("Word list");
  await expect(top(page).locator("[data-pick=which]")).toBeFocused();
});

test("what_was_settled_is_remembered_for_the_file", async ({ page }) => {
  await openChecks(page);
  await line(page, "word-3").click();
  await card(page).locator("[data-leave]").click();
  await expect(card(page)).toHaveAttribute("data-check-note", "anki:gap-word-4");
  if (isPhone(page)) await top(page).locator("[data-check-list]").click();
  await go(page).click();
  await top(page).getByRole("button", { name: "Import another file" }).click();
  await choose(page, "gaps.apkg");
  await expect(top(page).locator("[data-recalled]")).toBeVisible();
  await expect(tab(page, "check")).toContainText("15");
});

test("an_open_card_has_a_phones_screen_to_itself", async ({ page }) => {
  await openChecks(page);
  test.skip(!isPhone(page), "The card is beside the list there.");
  await line(page, "word-1").click();
  await expect(card(page)).toBeVisible();
  for (const gone of ["[data-tab=check]", "[data-plan-summary]", "[data-import-go]"]) await expect(top(page).locator(gone)).toBeHidden();
  await expect(top(page).getByRole("heading", { name: "Import", exact: true })).toBeHidden();
  await top(page).locator("[data-check-list]").click();
  await expect(line(page, "word-1")).toBeFocused();
  await expect(go(page)).toBeVisible();
});

test("one_still_to_settle_is_listed_though_all_above_it_are_settled", async ({ page }) => {
  await openChecks(page, "huge gaps.apkg");
  await line(page, "word-3").click();
  await card(page).locator("[data-use]", { hasText: "Meaning" }).click();
  await card(page).locator("[data-keep-all]").click();
  await expect(card(page)).toHaveAttribute("data-check-note", "anki:gap-word-299");
  if (isPhone(page)) await top(page).locator("[data-check-list]").click();
  // Eight settled are listed, and those between wait under the button.
  await expect(top(page).locator('[data-check-row^="anki:gap-word-"]')).toHaveCount(9);
  await expect(top(page).locator("[data-check-more]")).toHaveText("Show 100 more");
  await line(page, "back").click();
  await expect(card(page)).toHaveAttribute("data-check-note", "anki:gap-back");
  if (isPhone(page)) await top(page).locator("[data-check-list]").click();
  await expect(line(page, "word-299")).toBeVisible();
});

test("a_card_lacking_both_sides_stays_open_for_the_second", async ({ page }) => {
  await openChecks(page, "both gaps.apkg");
  await line(page, "both").click();
  await card(page).locator("[data-use]", { hasText: "Reading" }).click();
  await card(page).locator("[data-keep]").click();
  await expect(top(page).getByRole("heading", { name: "Choose the back" })).toBeVisible();
  await expect(card(page)).toHaveAttribute("data-check-note", "anki:gap-both");
  // The front shows what it was given, which isn't offered again, and nothing is picked for the back.
  await expect(card(page).locator(".half").first()).toContainText("made-up reading");
  await expect(card(page).locator("[data-use]", { hasText: "Reading" })).toHaveCount(0);
  await expect(card(page).locator("[data-keep]")).toBeDisabled();
  await card(page).locator("[data-use]", { hasText: "Meaning" }).click();
  await card(page).locator("[data-keep]").click();
  await expect(settled(page)).toContainText("kept");
  await expect(go(page)).toHaveText("Import 25 cards");
});

test("a_card_given_its_front_stays_open_though_the_others_were_left_out", async ({ page }) => {
  await openChecks(page, "both gaps.apkg");
  await line(page, "word-1").click();
  await card(page).locator("[data-leave-all]").click();
  await expect(settled(page)).toContainText("12 cards left out");
  if (isPhone(page) && !(await line(page, "both").isVisible())) await top(page).locator("[data-check-list]").click();
  await line(page, "both").click();
  await card(page).locator("[data-use]", { hasText: "Reading" }).click();
  await card(page).locator("[data-keep]").click();
  await expect(top(page).getByRole("heading", { name: "Choose the back" })).toBeVisible();
  await expect(card(page)).toHaveAttribute("data-check-note", "anki:gap-both");
});

test("all_given_their_front_are_asked_for_their_back_and_not_said_to_be_kept", async ({ page }) => {
  await openChecks(page, "two both gaps.apkg");
  await line(page, "word-1").click();
  await card(page).locator("[data-leave-all]").click();
  await expect(settled(page)).toContainText("12 cards left out");
  if (isPhone(page) && !(await line(page, "both").isVisible())) await top(page).locator("[data-check-list]").click();
  await line(page, "both").click();
  await card(page).locator("[data-use]", { hasText: "Reading" }).click();
  await card(page).locator("[data-keep-all]").click();
  await expect(top(page).getByRole("heading", { name: "Choose the back" })).toBeVisible();
  // Not kept yet, but the front can be taken back.
  await expect(settled(page)).toContainText("2 cards given a front");
  await settled(page).locator("[data-undo]").click();
  await expect(top(page).getByRole("heading", { name: "Choose the front" })).toBeVisible();
  await card(page).locator("[data-use]", { hasText: "Reading" }).click();
  await card(page).locator("[data-keep-all]").click();
  await expect(top(page).getByRole("heading", { name: "Choose the back" })).toBeVisible();
  // The front of this one alone can be changed whenever it's open.
  const key = await card(page).getAttribute("data-check-note");
  await card(page).locator("[data-change]").click();
  await expect(top(page).getByRole("heading", { name: "Choose the front" })).toBeVisible();
  await expect(card(page)).toHaveAttribute("data-check-note", key ?? "");
  await card(page).locator("[data-use]", { hasText: "Reading" }).click();
  await card(page).locator("[data-keep]").click();
  await expect(top(page).getByRole("heading", { name: "Choose the back" })).toBeVisible();
  await card(page).locator("[data-use]", { hasText: "Meaning" }).click();
  await card(page).locator("[data-keep-all]").click();
  await expect(settled(page)).toContainText("2 cards kept");
  await expect(go(page)).toHaveText("Import 26 cards");
});

test("a_card_no_longer_listed_leaves_the_way_out", async ({ page }) => {
  await openChecks(page);
  await line(page, "word-1").click();
  await card(page).locator("[data-own-words]").fill("mine");
  await card(page).locator("[data-keep]").click();
  await expect(card(page)).toHaveAttribute("data-check-note", "anki:gap-word-2");
  if (isPhone(page)) await top(page).locator("[data-check-list]").click();
  await tab(page, "types").click();
  await pick(page, "which", "5");
  await pick(page, "kind", "out");
  await tab(page, "check").click();
  await line(page, "word-1").click();
  await card(page).locator("[data-undo-one]").click();
  await expect(line(page, "word-1")).toHaveCount(0);
  // Another takes its place, and the focus.
  if (isPhone(page)) {
    await expect(tab(page, "check")).toBeVisible();
    await expect(top(page).locator("[data-check-row][aria-current]")).toBeFocused();
  } else await expect(top(page).locator("[data-section=check-card] h3")).toBeFocused();
});

test("undo_goes_back_to_a_card_far_down_its_list", async ({ page }) => {
  await openImport(page);
  await choose(page, "huge gaps.apkg");
  await row(page, "Made-up anatomy/Bones").locator("[data-open-deck]").click();
  const more = top(page).locator("[data-more-cards]");
  const far = top(page).locator("[data-card-row]", { hasText: "word 200" }).first();
  while ((await far.count()) === 0) await more.first().click();
  await far.locator("[data-check-card]").click();
  await expect(card(page)).toBeVisible();
  const key = await card(page).getAttribute("data-check-note");
  await card(page).locator("[data-leave]").click();
  await expect(card(page)).not.toHaveAttribute("data-check-note", key ?? "");
  await settled(page).locator("[data-undo]").click();
  await expect(card(page)).toHaveAttribute("data-check-note", key ?? "");
  await expect(top(page).locator("[data-section=check-card] h3")).toBeFocused();
});

test("words_typed_for_a_card_are_there_on_coming_back_to_it", async ({ page }) => {
  await openChecks(page);
  const list = top(page).locator("[data-check-list]");
  await line(page, "back").click();
  await card(page).locator("[data-own-words]").fill("Half an ans");
  if (isPhone(page)) await list.click();
  await line(page, "front").click();
  await expect(card(page).locator("[data-own-words]")).toHaveValue("");
  if (isPhone(page)) await list.click();
  await line(page, "back").click();
  await expect(card(page).locator("[data-own-words]")).toHaveValue("Half an ans");
});

test("what_was_settled_is_there_after_leaving_the_page", async ({ page }) => {
  await openChecks(page);
  await line(page, "back").click();
  await card(page).locator("[data-leave]").click();
  await expect(tab(page, "check")).toContainText("15");
  if (isPhone(page)) await top(page).locator("[data-check-list]").click();
  await page.keyboard.press("Escape");
  await expect(top(page)).toHaveAttribute("data-page", "home");
  await top(page).getByRole("button", { name: "New", exact: true }).click();
  await page.getByRole("menuitem", { name: "Import…" }).click();
  await choose(page, "gaps.apkg");
  await expect(top(page).locator("[data-recalled]")).toBeVisible();
  await expect(tab(page, "check")).toContainText("15");
});

test("a_card_opened_from_its_row_takes_the_focus", async ({ page }) => {
  await openImport(page);
  await choose(page, "gaps.apkg");
  await row(page, "Made-up anatomy/Bones").locator("[data-open-deck]").click();
  await top(page).locator("[data-check-card]", { hasText: "No front" }).click();
  await expect(top(page).getByRole("heading", { name: "Write the front" })).toBeFocused();
});

test("the_last_card_settled_can_be_undone", async ({ page }) => {
  await openChecks(page);
  for (const key of ["front", "picture-0", "word-1", "back"]) {
    const list = top(page).locator("[data-check-list]");
    if (await list.isVisible()) await list.click();
    await line(page, key).click();
    const all = card(page).locator("[data-leave-all]");
    await ((await all.count()) > 0 ? all : card(page).locator("[data-leave]")).click();
    await expect(settled(page)).toContainText("left out");
  }
  await expect(tab(page, "check")).toContainText("all settled");
  await settled(page).locator("[data-undo]").click();
  await expect(tab(page, "check")).toContainText("1");
  await expect(card(page)).toHaveAttribute("data-check-note", "anki:gap-back");
});

for (const width of [900, 960, 1024]) {
  test(`the_card_to_check_fits_a_window_${String(width)}_wide`, async ({ page }) => {
    test.skip(isPhone(page), "A computer's window.");
    await page.setViewportSize({ width, height: 700 });
    await openChecks(page);
    await line(page, "word-3").click();
    await card(page).locator("[data-use]", { hasText: "Meaning" }).click();
    const over = await top(page).evaluate((root) => {
      const right = root.getBoundingClientRect().right;
      return [...root.querySelectorAll<HTMLElement>("[data-check] :is(button, h3, p, label)")].filter((e) => e.checkVisibility() && (e.getBoundingClientRect().right > right || e.scrollWidth > e.clientWidth + 1)).map((e) => e.textContent.trim());
    });
    expect(over).toEqual([]);
  });
}

test("the_bar_adds_up_for_a_file_imported_again", async ({ page }) => {
  await openImport(page);
  await choose(page, "gaps.apkg");
  await go(page).click();
  await top(page).getByRole("button", { name: "Import another file" }).click();
  await choose(page, "gaps.apkg");
  await expect(go(page)).toHaveText(/^Add \d+, update \d+$/u);
  const figures = await Promise.all([go(page), top(page).locator("[data-staying-out]"), top(page).locator("[data-staying-here]")].map((at) => at.textContent()));
  expect(figures.flatMap((words) => words?.match(/\d+/gu) ?? []).reduce((sum, n) => sum + Number(n), 0)).toBe(41);
  // On one line, with the figures beside it or over it.
  expect((await go(page).boundingBox())?.height ?? 0).toBeLessThanOrEqual(48);
});

test("the_bar_holds_its_words_at_large_text", async ({ page }) => {
  test.skip(!isPhone(page), "A phone's bar.");
  await openImport(page);
  await choose(page, "gaps.apkg");
  await setTextSize(page, "200%");
  await expect(go(page)).toBeVisible();
  expect(await go(page).evaluate((e) => [e.scrollWidth <= e.clientWidth + 1, e.scrollHeight <= e.clientHeight + 1])).toEqual([true, true]);
  expect(await top(page).evaluate((root) => root.scrollWidth - root.clientWidth)).toBeLessThanOrEqual(0);
  const cut = await top(page).locator("[data-tab]").evaluateAll((all) => all.filter((e) => e.scrollWidth > e.clientWidth + 1).map((e) => e.textContent.trim()));
  expect(cut).toEqual([]);
  // It no longer covers the page: it is past the end of what shows.
  await expect(go(page)).not.toBeInViewport();
  await go(page).scrollIntoViewIfNeeded();
  await expect(go(page)).toBeInViewport();
});

test("the_views_fit_the_page_and_every_press_is_big_enough", async ({ page }) => {
  await openChecks(page);
  for (const name of ["decks", "types", "check"]) {
    await tab(page, name).click();
    const { over, small } = await top(page).evaluate((root, least) => {
      const presses = [...root.querySelectorAll<HTMLElement>("button, summary")].filter((e) => e.checkVisibility() && !e.classList.contains("visually-hidden"));
      return { over: root.scrollWidth - root.clientWidth, small: presses.filter((e) => e.getBoundingClientRect().height < least).map((e) => `${e.textContent.trim()} ${String(e.getBoundingClientRect().height)}`) };
    }, isPhone(page) ? 44 : 24);
    expect(over, name).toBeLessThanOrEqual(0);
    expect(small, name).toEqual([]);
  }
});
