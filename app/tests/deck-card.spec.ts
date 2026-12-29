// SPDX-License-Identifier: AGPL-3.0-or-later
// The deck card and the Ready panel on Home (decisions 120 and 124 to 135):
// names in line, the bar and its learn-by post, time or the next review,
// the day's ring with its key, the main number setting, and the sort.
import { expect, test, type Locator, type Page } from "@playwright/test";
import { setTextSize } from "./text-size";
import { openTopic } from "./open-settings";

interface Fake {
  deckNamed(name: string): string;
  createDeck(name: string, collection: null): Promise<string>;
  addCard(deck: string, kind: string, front: string, back: string): string;
  setDeckCourse(deck: string, change: { assessments?: string[] }): Promise<void>;
}

function home(page: Page): Locator {
  return page.locator("[data-page=home]");
}

/** The deck named exactly `name`. */
function deck(page: Page, name: string): Locator {
  const named = new RegExp(`^${name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}$`);
  return home(page).locator("[data-deck]").filter({ has: page.locator("[data-name]", { hasText: named }) });
}

/** The names' left edges, a section at a time. */
async function nameEdges(page: Page): Promise<number[][]> {
  return home(page)
    .locator("[data-collection-section]")
    .evaluateAll((sections) => sections.map((s) => [...s.querySelectorAll("[data-name]")].map((el) => Math.round(el.getBoundingClientRect().left))));
}

test("names_line_up_on_every_card", async ({ page }) => {
  await page.goto("/");
  await expect(home(page).locator("[data-deck]").first()).toBeVisible();
  const edges = await nameEdges(page);
  expect(edges.flat().length).toBeGreaterThan(3);
  for (const section of edges) {
    // A tilted pile moves its card by a pixel or so at most.
    expect(Math.max(...section) - Math.min(...section)).toBeLessThanOrEqual(2);
  }
});

test("the_card_says_time_or_the_next_review", async ({ page }) => {
  await page.goto("/");
  // Cards left today: about how long they take.
  const busy = home(page).locator("[data-deck]").filter({ has: page.locator("[data-time]") }).first();
  await expect(busy.locator("[data-time]")).toHaveText(/^\d+ min$/);
  await expect(busy.locator("[data-next]")).toHaveCount(0);
  // Nothing left: when it comes round again, and a faint 0 in its ring.
  await page.goto("/?library=resting");
  const resting = deck(page, "Spanish verbs");
  await expect(resting.locator("[data-next]")).toHaveText(/^(later today|tomorrow|[A-Z][a-z]{2}|\d{1,2} [A-Z][a-z]{2})$/);
  await expect(resting.locator("[data-time]")).toHaveCount(0);
  await expect(resting.locator("[data-left]")).toHaveText("0");
  await expect(resting).toHaveAccessibleName(/^Spanish verbs, resting, next review /);
});

test("a_deck_done_today_closes_its_ring_with_a_tick", async ({ page }) => {
  await page.goto("/?library=resting");
  const done = deck(page, "Anatomy");
  await expect(done.locator("[data-tick]")).toBeVisible();
  await expect(done.locator("[data-ring]")).toHaveAttribute("data-finished", "true");
  await expect(done.locator("[data-arc]")).toHaveCount(1);
  await expect(done.locator("[data-arc=done]")).toHaveCount(1);
  await expect(done).toHaveAccessibleName(/^Anatomy, done today/);
});

test("the_learn_by_date_sits_at_the_bar_s_end", async ({ page }) => {
  await page.clock.install({ time: new Date(2026, 11, 14, 9, 0) });
  await page.goto("/");
  const name = await home(page).locator("[data-deck] [data-name]").first().innerText();
  await page.evaluate(async (named) => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    await fake.setDeckCourse(fake.deckNamed(named), { assessments: ["2026-11-02", "2027-02-10", "2027-05-01"] });
    window.dispatchEvent(new Event("focus"));
  }, name);
  const card = deck(page, name);
  const post = card.locator("[data-learn-by]");
  // The soonest still to come, not one already past.
  await expect(post).toHaveText("10 Feb");
  const [bar, at] = await boxes(card.locator("[data-bar]"), post);
  expect(at.x).toBeGreaterThanOrEqual(bar.x + bar.width);
  expect(at.x - (bar.x + bar.width)).toBeLessThan(12);
  expect(Math.abs(at.y + at.height / 2 - (bar.y + bar.height / 2))).toBeLessThan(6);
});

test("the_ready_panel_shows_the_day_s_ring_and_its_key", async ({ page }) => {
  await page.goto("/");
  const panel = home(page).locator("[data-ready]");
  const day = panel.locator("[data-ready-day]");
  await expect(day).toBeVisible();
  const cards = Number(await day.getAttribute("data-cards"));
  expect(cards).toBeGreaterThan(0);
  await expect(day.locator("[data-ring] [data-left]")).toHaveText(cards.toLocaleString("en-AU"));
  // The key: a colour bar, a number and a word, for each part of the ring.
  for (const [key, word] of [["done", "done today"], ["new", "new"], ["due", "due"]] as const) {
    await expect(day.locator(`[data-key=${key}]`)).toContainText(word);
  }
  const fresh = Number(await day.locator("[data-key=new] b").innerText());
  const due = Number((await day.locator("[data-key=due] b").innerText()).replace(/,/g, ""));
  expect(fresh + due).toBe(cards);
  await expect(day.locator("[data-ready-time]")).toHaveText(/^\d+ min$/);
  await expect(panel).toHaveAccessibleName(new RegExp(`^${cards.toLocaleString("en-AU")} to do today: `));
  // A tray, not one more pile: no shadow under it.
  expect(await panel.evaluate((el) => getComputedStyle(el).boxShadow)).toMatch(/inset/);
  await expect(panel.getByRole("button", { name: "Review all" })).toBeVisible();
});

test("due_counts_add_up_and_new_cards_sit_beside_them", async ({ page }) => {
  // Decision 161: the day's new cards are shared, so no deck counts them as its own.
  await page.goto("/");
  const due = Number((await home(page).locator("[data-ready-day] [data-key=due] b").innerText()).replace(/,/g, ""));
  const shown = await home(page)
    .locator("[data-deck]")
    .evaluateAll((decks) => decks.map((d) => ({ id: d.getAttribute("data-deck") ?? "", ring: d.querySelector("[data-left]")?.textContent ?? "0", due: d.getAttribute("data-due") })));
  expect(shown.length).toBeGreaterThan(3);
  for (const d of shown) expect(d.ring.replace(/,/g, "")).toBe(d.due);
  expect(shown.reduce((sum, d) => sum + Number(d.due), 0)).toBe(due);
  if ((page.viewportSize()?.width ?? 0) >= 1000) {
    const busy = shown.find((d) => d.due !== "0");
    await expect(page.locator(`[data-sidebar-deck="${busy?.id ?? ""}"] .due`)).toHaveText(busy?.ring ?? "");
  }
  const fresh = home(page).locator("[data-deck] [data-new]").first();
  await expect(fresh).toHaveText(/^up to \d+ new$/);
});

test("a_deck_with_only_new_cards_says_so_plainly", async ({ page }) => {
  await page.goto("/");
  await expect(home(page).locator("[data-deck]").first()).toBeVisible();
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    const id = await fake.createDeck("Only new", null);
    for (let i = 0; i < 4; i += 1) fake.addCard(id, "basic", `Front ${String(i)}`, "Back");
    window.dispatchEvent(new Event("focus"));
  });
  const card = deck(page, "Only new");
  await expect(card.locator("[data-left]")).toHaveText("0");
  const fresh = card.locator("[data-new]");
  await expect(fresh).toHaveText("up to 4 new");
  // Where nothing is due the new cards lead, in ink rather than muted.
  const ink = await card.locator("[data-name]").evaluate((el) => getComputedStyle(el).color);
  await expect(fresh).toHaveCSS("color", ink);
  await expect(card).toHaveAccessibleName(/^Only new, 0 due, up to 4 new, /);
});

test("the_minutes_setting_swaps_the_main_number", async ({ page }) => {
  await page.goto("/");
  const busy = home(page).locator("[data-deck]").filter({ has: page.locator("[data-time]") }).first();
  const minutes = (await busy.locator("[data-time]").innerText()).replace(" min", "");
  const cards = await busy.locator("[data-left]").innerText();
  expect(minutes).not.toBe(cards);
  const name = await busy.locator("[data-name]").innerText();
  await (await openTopic(page, "appearance")).locator("[data-setting=ringShows] [data-choice=minutes]").click();
  await page.locator("[data-place=home]").first().click();
  const same = deck(page, name);
  await expect(same.locator("[data-left]")).toHaveText(minutes);
  // The line under the bar now says the cards instead.
  await expect(same.locator("[data-cards]")).toHaveText(`${cards} due`);
});

test("the_sort_choice_stays_after_a_restart", async ({ page }) => {
  await page.goto("/");
  const names = home(page).locator("[data-collection-section]").first().locator("[data-name]");
  await expect(names.first()).toBeVisible();
  await home(page).getByRole("button", { name: /^Sort by / }).click();
  await page.getByRole("menuitemradio", { name: "Name" }).click();
  await expect(home(page).locator("[data-sort-key]")).toHaveText("Name");
  await home(page).locator("[data-sort-way]").click();
  await expect(home(page).locator("[data-sort-way]")).toHaveText("Z to A");
  const sorted = await names.allInnerTexts();
  expect(sorted).toEqual([...sorted].sort((a, b) => b.localeCompare(a, "en-AU", { numeric: true, sensitivity: "base" })));
  await page.reload();
  await expect(home(page).locator("[data-sort-key]")).toHaveText("Name");
  await expect(home(page).locator("[data-sort-way]")).toHaveText("Z to A");
  expect(await names.allInnerTexts()).toEqual(sorted);
});

test("new_is_the_same_blue_on_the_card_and_the_deck_page", async ({ page }) => {
  // One colour, one meaning (decision 132): blue is new wherever a bar shows it.
  await page.goto("/");
  const card = home(page).locator("[data-deck]").filter({ has: page.locator("[data-bar] .n") }).first();
  const blue = await card.locator("[data-bar] .n").evaluate((el) => getComputedStyle(el).backgroundColor);
  await card.click();
  const deckPage = page.locator("[data-page=deck][data-top]");
  await expect(deckPage.locator(".bar .new")).toHaveCSS("background-color", blue);
  await expect(deckPage.locator(".key.new")).toHaveCSS("background-color", blue);
});

/** Both boxes at one moment: Home redrawn between two measures moves what's under it. */
async function boxes(a: Locator, b: Locator): Promise<[DOMRect, DOMRect]> {
  const other = await b.elementHandle();
  const [one, two] = await a.evaluate((el, other) => [el, other].map((each) => each?.getBoundingClientRect().toJSON() as DOMRect | undefined), other);
  if (!one?.width || !two?.width) throw new Error("not drawn");
  return [one, two];
}

/** How far apart the middles of two boxes are, up and down. */
async function offMiddle(a: Locator, b: Locator): Promise<number> {
  const [one, two] = await boxes(a, b);
  return Math.abs(one.y + one.height / 2 - (two.y + two.height / 2));
}

test("the_sort_key_sits_level_with_its_way_and_the_view_toggle", async ({ page }) => {
  await page.goto("/");
  const key = home(page).locator("[data-sort-key]");
  await expect(key).toBeVisible();
  expect(await offMiddle(key, home(page).locator("[data-sort-way]"))).toBeLessThanOrEqual(1);
  expect(await offMiddle(key, home(page).locator("[data-layout=table]"))).toBeLessThanOrEqual(1);
});

test("the_sort_key_is_pressed_anywhere_in_its_half", async ({ page }) => {
  await page.goto("/");
  await expect(home(page).locator("[data-sort-key]")).toBeVisible();
  // The half narrows once its font arrives, so a place measured before then can miss it.
  await page.evaluate(() => document.fonts.ready);
  const half = await home(page).locator("[data-sort-key]").locator("xpath=ancestor::*[contains(@class, 'field')]").boundingBox();
  if (!half) throw new Error("not drawn");
  const middle = half.x + half.width / 2;
  for (const [x, y] of [[middle, half.y + 2], [middle, half.y + half.height - 2], [half.x + half.width - 2, half.y + half.height / 2]] as const) {
    await page.mouse.click(x, y);
    await expect(page.getByRole("menuitemradio", { name: "Name" })).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("menuitemradio")).toHaveCount(0);
  }
});

test("the_ready_panel_is_padded_once", async ({ page }) => {
  await page.goto("/");
  const panel = home(page).locator("[data-ready]");
  await expect(panel.locator("[data-ready-day]")).toBeVisible();
  // Its two halves carry the padding and meet its edges, so the line
  // between them runs the panel's whole height (or width, on a phone).
  expect(await panel.evaluate((el) => getComputedStyle(el).padding)).toBe("0px");
});

test("the_ready_panel_runs_across_on_a_wide_screen_and_stacks_on_a_phone", async ({ page }) => {
  await page.goto("/");
  const panel = home(page).locator("[data-ready]");
  await expect(panel.locator("[data-ready-day]")).toBeVisible();
  const box = async (at: Locator) => {
    const found = await at.boundingBox();
    if (!found) throw new Error("not drawn");
    return found;
  };
  const tray = await box(panel);
  const numbers = await Promise.all(["[data-key=done] b", "[data-key=new] b", "[data-key=due] b", "[data-ready-time] b"].map((at) => box(panel.locator(at))));
  const go = await box(panel.locator("[data-review-open]"));
  if ((page.viewportSize()?.width ?? 0) >= 1000) {
    // The counts and the time run across, level with each other.
    for (const at of numbers) expect(Math.abs(at.y - (numbers[0]?.y ?? 0))).toBeLessThanOrEqual(1);
    expect(go.x).toBeGreaterThan((numbers[3]?.x ?? 0) + (numbers[3]?.width ?? 0));
  } else {
    // The key stacks as a ledger, and the button fills the panel.
    expect((numbers[3]?.y ?? 0)).toBeGreaterThan((numbers[0]?.y ?? 0) + 20);
    expect(tray.width - go.width).toBeLessThanOrEqual(40);
  }
});

for (const main of ["cards", "minutes"] as const) test(`the_ready_panel_is_spaced_evenly_to_its_edges_at_every_width_showing_${main}`, async ({ page }) => {
  await page.goto("/");
  await (await openTopic(page, "appearance")).locator(`[data-setting=ringShows] [data-choice=${main}]`).click();
  for (const width of [390, 700, 900, 1100, 1280, 1600]) {
    await page.setViewportSize({ width, height: 900 });
    await page.goto("/?library=");
    const panel = home(page).locator("[data-ready]");
    await expect(panel.locator("[data-ready-time]")).toContainText(main === "minutes" ? "cards" : "min");
    await page.evaluate(() => document.fonts.ready);
    const seen = await panel.evaluate((tray) => {
      const of = tray.getBoundingClientRect();
      // What is seen of an element: its words and marks, not the room it has.
      const ink = (els: Element[]) => {
        const parts = els.flatMap((el) => [...el.querySelectorAll("b, i, svg, li > span, .time > span")]).map((part) => {
          const range = document.createRange();
          range.selectNodeContents(part);
          return part.matches("i, svg") ? part.getBoundingClientRect() : range.getBoundingClientRect();
        });
        return { left: Math.min(...parts.map((r) => r.left)) - of.left, right: Math.max(...parts.map((r) => r.right)) - of.left };
      };
      const box = (selector: string) => {
        const r = tray.querySelector(selector)?.getBoundingClientRect() ?? new DOMRect();
        return { left: r.left - of.left, right: r.right - of.left };
      };
      const keys = [...tray.querySelectorAll("[data-key]")];
      const time = tray.querySelector("[data-ready-time]") as Element;
      const across = getComputedStyle(tray.querySelector(".keys") as Element).display === "contents";
      return { width: of.width, across, divide: box(".divide"), ring: box(".arcs"), parts: across ? [...keys.map((key) => ink([key])), box(".sumline"), ink([time])] : [ink([...keys, time])], go: box("[data-review-open]"), bar: box("[data-library-progress] > :last-child") };
    });
    if (width >= 1100) expect(seen.across, `one row at ${String(width)}`).toBe(true);
    // On a phone there is one column, and the button is under it.
    const beside = seen.divide.right > seen.divide.left;
    const end = beside ? seen.divide.left : seen.width;
    const run = [{ left: 0, right: 0 }, seen.ring, ...seen.parts, { left: end, right: end }];
    const gaps = run.slice(1).map((part, i) => part.left - (run[i]?.right ?? 0));
    expect(Math.max(...gaps) - Math.min(...gaps), `gaps at ${String(width)}: ${gaps.map((g) => g.toFixed(1)).join(", ")}`).toBeLessThan(4);
    expect(Math.min(...gaps), `room at ${String(width)}`).toBeGreaterThanOrEqual(20);
    // Review all is in the middle of its own column.
    const sides = [seen.go.left - (beside ? seen.divide.right : 0), seen.width - seen.go.right];
    expect(Math.abs((sides[0] ?? 0) - (sides[1] ?? 0)), `Review all at ${String(width)}: ${sides.map((g) => g.toFixed(1)).join(", ")}`).toBeLessThan(1);
    expect(Math.min(...sides), `room beside Review all at ${String(width)}`).toBeGreaterThanOrEqual(20);
    expect(Math.abs(seen.bar.left - (seen.width - seen.bar.right)), `the bar's edges at ${String(width)}`).toBeLessThan(1);
    expect(seen.bar.left, `room beside the bar at ${String(width)}`).toBeGreaterThanOrEqual(20);
  }
});

test("the_ready_panel_fits_at_every_width_and_text_size", async ({ page }) => {
  await page.goto("/");
  const panel = home(page).locator("[data-ready]");
  await expect(panel.locator("[data-ready-day]")).toBeVisible();
  for (const [width, size] of [[320, "100%"], [390, "200%"], [760, "100%"], [900, "100%"], [1024, "100%"], [1180, "100%"], [1280, "200%"], [1920, "100%"]] as const) {
    await page.setViewportSize({ width, height: 800 });
    await setTextSize(page, size);
    await expect
      .poll(async () =>
        panel.evaluate((el) => {
          const tray = el.getBoundingClientRect();
          const parts = [...el.querySelectorAll("b, i, li span, button, [data-ring], [data-ready-time], [data-bar]")].map((p) => p.getBoundingClientRect());
          return parts.filter((p) => p.left < tray.left - 0.5 || p.right > tray.right + 0.5).length;
        }),
        { message: `${String(width)} px at ${size}` },
      )
      .toBe(0);
    // No part of the key runs into the next.
    const clash = await panel.locator("[data-ready-day] li, [data-ready-time]").evaluateAll((els) => {
      const boxes = els.map((el) => {
        const all = [...el.children].map((c) => c.getBoundingClientRect());
        return { l: Math.min(...all.map((b) => b.left)), r: Math.max(...all.map((b) => b.right)), t: Math.min(...all.map((b) => b.top)), b: Math.max(...all.map((b) => b.bottom)) };
      });
      return boxes.some((a, i) => boxes.slice(i + 1).some((b) => a.l < b.r && b.l < a.r && a.t < b.b - 1 && b.t < a.b - 1));
    });
    expect(clash, `${String(width)} px at ${size}`).toBe(false);
  }
});

test("the_top_panel_says_what_the_bar_s_colours_mean", async ({ page }) => {
  // Decision 169: one bar for the whole library is the key to every small one.
  await page.goto("/");
  const whole = home(page).locator("[data-ready] [data-library-progress]");
  await expect(whole).toBeVisible();
  const held = await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: { decks(day: { zone: string; now: number }): Promise<{ decks: { total: number; mastered: number; learning: number; unreviewed: number }[] }> } }).kataFake;
    const { decks } = await fake.decks({ zone: Intl.DateTimeFormat().resolvedOptions().timeZone, now: Date.now() });
    const sum = (key: "total" | "mastered" | "learning" | "unreviewed") => decks.reduce((all, d) => all + d[key], 0);
    return { total: sum("total"), mastered: sum("mastered"), learning: sum("learning"), unreviewed: sum("unreviewed") };
  });
  const n = (count: number) => count.toLocaleString("en-AU");
  await expect(whole.locator("[data-total]")).toHaveText(`${n(held.total)} cards in all`);
  const small = home(page).locator("[data-deck] [data-bar]").first();
  const ground = (at: Locator) => at.evaluate((el) => getComputedStyle(el).backgroundColor);
  for (const [part, word, count, mark] of [["mastered", "mastered", held.mastered, ".m"], ["learning", "learning", held.learning, ".l"], ["new", "new", held.unreviewed, ".n"]] as const) {
    const key = whole.locator(`[data-part=${part}]`);
    await expect(key).toHaveText(`${n(count)} ${word}`);
    expect(await ground(key.locator("i"))).toBe(await ground(small.locator(mark)));
  }
  // None suspended: nothing said of it.
  await expect(whole.locator("[data-part]")).toHaveCount(3);
});

test("suspended_cards_are_not_shown_as_new", async ({ page }) => {
  await page.goto("/");
  await expect(home(page).locator("[data-deck]").first()).toBeVisible();
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake & { suspendElsewhere(card: string): void } }).kataFake;
    const id = await fake.createDeck("Half asleep", null);
    const cards = Array.from({ length: 4 }, (_, i) => fake.addCard(id, "basic", `Front ${String(i)}`, "Back"));
    for (const card of cards.slice(0, 3)) fake.suspendElsewhere(card);
    window.dispatchEvent(new Event("focus"));
  });
  const bar = deck(page, "Half asleep").locator("[data-bar]");
  await expect(bar).toBeVisible();
  const share = await bar.evaluate((el) => (el.querySelector(".n")?.getBoundingClientRect().width ?? 0) / el.getBoundingClientRect().width);
  expect(share).toBeGreaterThan(0.2);
  expect(share).toBeLessThan(0.3);
  // The panel counts them apart, so its numbers add up to the total.
  const whole = home(page).locator("[data-library-progress]");
  // Hollow in the key and in the bar, not a fourth colour, and drawn to be seen.
  const line = await page.evaluate(() => {
    const probe = document.createElement("i");
    probe.style.color = "var(--line)";
    document.body.append(probe);
    const colour = getComputedStyle(probe).color;
    probe.remove();
    return colour;
  });
  for (const mark of [whole.locator("[data-part=suspended] i"), whole.locator("[data-bar] .s"), bar.locator(".s")]) {
    const drawn = await mark.evaluate((el) => ({ shadow: getComputedStyle(el).boxShadow, ground: getComputedStyle(el).backgroundColor, width: el.getBoundingClientRect().width }));
    expect(drawn.shadow).toContain("inset");
    expect(drawn.shadow).toContain(line);
    expect(drawn.ground).toBe("rgba(0, 0, 0, 0)");
    // Wide enough to see through, however few they are.
    expect(drawn.width).toBeGreaterThanOrEqual(5);
  }
  await expect(whole.locator("[data-part=suspended]")).toHaveText("3 suspended");
  const parts = (await whole.locator("[data-part] b").allInnerTexts()).map((t) => Number(t.replace(/,/g, "")));
  const total = Number((await whole.locator("[data-total] b").innerText()).replace(/,/g, ""));
  expect(parts.reduce((a, b) => a + b, 0)).toBe(total);
});

test("the_sort_bar_and_the_view_toggle_share_one_style", async ({ page }) => {
  // Decision 164: both raised and white, the chosen half shaded.
  await page.goto("/");
  const look = (at: Locator) =>
    at.evaluate((el) => {
      const s = getComputedStyle(el);
      return { ground: s.backgroundColor, shadow: s.boxShadow, size: s.fontSize, height: Math.round(el.getBoundingClientRect().height) };
    });
  const sort = home(page).getByRole("group", { name: "Sort decks" });
  const view = home(page).getByRole("group", { name: "Show decks as" });
  expect(await look(view)).toEqual(await look(sort));
  const ground = (at: Locator) => at.evaluate((el) => getComputedStyle(el).backgroundColor);
  const select = await page.evaluate(() => {
    const probe = document.createElement("i");
    probe.style.backgroundColor = "var(--select)";
    document.body.append(probe);
    const colour = getComputedStyle(probe).backgroundColor;
    probe.remove();
    return colour;
  });
  expect(await ground(view.locator("[aria-pressed=true]"))).toBe(select);
  expect(await ground(view.locator("[aria-pressed=false]"))).not.toBe(select);
});

test("a_learn_by_date_makes_its_card_no_taller", async ({ page }) => {
  await page.goto("/");
  const card = deck(page, "Anatomy");
  await expect(card).toBeVisible();
  const height = () => card.evaluate((el) => (el as HTMLElement).offsetHeight);
  const before = await height();
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    await fake.setDeckCourse(fake.deckNamed("Anatomy"), { assessments: [`${String(new Date().getFullYear() + 1)}-02-10`] });
    window.dispatchEvent(new Event("focus"));
  });
  await expect(card.locator("[data-learn-by]")).toHaveText("10 Feb");
  expect(await height()).toBe(before);
});

test("a_card_s_words_keep_clear_of_its_ring_at_large_text", async ({ page }) => {
  await page.goto("/");
  await expect(deck(page, "Anatomy")).toBeVisible();
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    await fake.setDeckCourse(fake.deckNamed("Anatomy"), { assessments: [`${String(new Date().getFullYear() + 1)}-02-10`] });
    window.dispatchEvent(new Event("focus"));
  });
  await expect(deck(page, "Anatomy").locator("[data-learn-by]")).toBeVisible();
  for (const size of ["100%", "200%"]) {
    await setTextSize(page, size);
    const { over, measured } = await deck(page, "Anatomy").evaluate((card) => {
      const ringEl = card.querySelector("[data-ring]");
      const ring = ringEl?.getBoundingClientRect().left ?? 0;
      const words = document.createRange();
      const walk = document.createTreeWalker(card, NodeFilter.SHOW_TEXT);
      let most = -Infinity;
      let measured = 0;
      while (walk.nextNode()) {
        const at = walk.currentNode;
        if (ringEl?.contains(at) || at.parentElement?.closest(".sr-only") || !at.textContent?.trim()) continue;
        words.selectNodeContents(at);
        const box = words.getBoundingClientRect();
        if (box.width <= 1) continue;
        measured += 1;
        most = Math.max(most, box.right);
      }
      return { over: most - ring, measured };
    });
    // The name, the learn-by date, the new cards and the minutes, at least.
    expect(measured, size).toBeGreaterThanOrEqual(4);
    expect(over, size).toBeLessThanOrEqual(0);
  }
});

test("the_library_s_counts_stay_in_the_panel_at_the_largest_text", async ({ page }) => {
  await page.goto("/");
  const whole = home(page).locator("[data-library-progress]");
  await expect(whole).toBeVisible();
  await page.setViewportSize({ width: 390, height: 844 });
  // The largest iOS Dynamic Type size.
  await setTextSize(page, "331%");
  const over = await whole.evaluate((el) => {
    const edge = el.getBoundingClientRect().right;
    return Math.max(...[...el.querySelectorAll("p, li, span, b, [data-bar]")].map((p) => p.getBoundingClientRect().right)) - edge;
  });
  expect(over).toBeLessThanOrEqual(0);
});
