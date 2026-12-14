// SPDX-License-Identifier: AGPL-3.0-or-later
// Writing one card over the made-up library: added from its deck, changed
// and saved as you go, a change from another window never overwritten,
// images and pastes, the size meter, the card previewed as studied, and
// code formatted on the device.
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { expect, test, type Locator, type Page } from "@playwright/test";

interface Fake {
  createDeck(name: string, collection: null): Promise<string>;
  addCard(deck: string, kind: string, front: string, back: string): string;
  editBack(card: string, back: string): void;
  browseAsked(query: string, card: string | null): void;
  deleteCard(card: string): void;
  slowWrites(ms: number): void;
  cardForEdit(id: string): Promise<{ kind: string; front: string; back: string; extra: string; choices: string[] } | null>;
  browse(query: { text: string; state: null; deck: string | null }, after: null, limit: number): Promise<{ rows: { id: string }[] }>;
}

function top(page: Page): Locator {
  return page.locator("[data-page][data-top]");
}

function exactly(name: string): RegExp {
  return new RegExp(`^${name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}$`);
}

function field(page: Page, name: string): Locator {
  return top(page).locator(`[data-field=${name}] .cm-content`);
}

/** Wait until no page is sliding, so a click lands where it aims. */
async function still(page: Page): Promise<void> {
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          document.getAnimations().filter((a) => {
            const target = a.effect instanceof KeyframeEffect ? a.effect.target : null;
            return a.playState === "running" && target instanceof Element && target.matches("[data-page]");
          }).length,
      ),
    )
    .toBe(0);
}

/** An empty library with one deck, and `cards` in it (front, back); the deck's id and the cards'. */
async function library(page: Page, cards: [string, string][] = []): Promise<{ deck: string; ids: string[] }> {
  await page.goto("/?library=empty");
  await page.waitForFunction(() => "kataFake" in window);
  return page.evaluate(async (cards) => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    const deck = await fake.createDeck("Capitals", null);
    const ids = cards.map(([front, back]) => fake.addCard(deck, "basic", front, back));
    window.dispatchEvent(new Event("focus"));
    return { deck, ids };
  }, cards);
}

async function openDeck(page: Page): Promise<void> {
  await page.locator("[data-page=home] [data-deck]").filter({ has: page.locator("[data-name]", { hasText: exactly("Capitals") }) }).click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("Capitals");
  await still(page);
}

async function newCard(page: Page): Promise<void> {
  await library(page);
  await newCardHere(page);
}

/** From Home, open the deck and its editor. */
async function newCardHere(page: Page): Promise<void> {
  await openDeck(page);
  await top(page).getByRole("button", { name: "Add card", exact: true }).click();
  await expect(top(page)).toHaveAttribute("data-page", "editor");
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("New card");
  await still(page);
}

/** Open card `id` to edit, through its deck and its page. */
async function editCard(page: Page, id: string): Promise<void> {
  await openDeck(page);
  await top(page).locator(`[data-card="${id}"]`).click();
  await expect(top(page)).toHaveAttribute("data-page", "card");
  await still(page);
  await top(page).getByRole("button", { name: "Edit" }).click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("Edit card");
  await still(page);
}

/** Until field `name` knows it lost focus: CodeMirror hears of it a moment later. */
async function left(page: Page, name: string): Promise<void> {
  await expect(top(page).locator(`[data-field=${name}] .cm-editor`)).not.toHaveClass(/cm-focused/);
}

async function write(page: Page, name: string, text: string): Promise<void> {
  await field(page, name).click();
  await page.keyboard.type(text);
}

async function stored(page: Page, id: string): Promise<{ kind: string; front: string; back: string; extra: string; choices: string[] } | null> {
  return page.evaluate((id) => (window as unknown as { kataFake: Fake }).kataFake.cardForEdit(id), id);
}

/** Paste into field `name`, as the clipboard would: files, or text with its HTML. */
async function paste(page: Page, name: string, what: { files?: { name: string; type: string; bytes: number[] }[]; text?: string; html?: string }): Promise<void> {
  await field(page, name).click();
  await field(page, name).evaluate((content, what) => {
    const files = (what.files ?? []).map((f) => new File([new Uint8Array(f.bytes)], f.name, { type: f.type }));
    const data = {
      files,
      types: [...(files.length > 0 ? ["Files"] : []), ...(what.html ? ["text/html"] : []), ...(what.text ? ["text/plain"] : [])],
      getData: (type: string) => (type === "text/plain" ? (what.text ?? "") : type === "text/html" ? (what.html ?? "") : ""),
    };
    const event = new Event("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(event, "clipboardData", { value: data });
    content.dispatchEvent(event);
  }, what);
}

const PNG = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13];

test("add_a_basic_card_from_the_deck", async ({ page }) => {
  await newCard(page);
  await write(page, "front", "Capital of Peru?");
  await write(page, "back", "Lima");
  await top(page).getByRole("button", { name: /^Add card/ }).click();
  await expect(top(page).locator("[data-editor-note]")).toHaveText("Added to Capitals.");
  await expect(field(page, "front")).toHaveText("");
  await top(page).getByRole("button", { name: "Back", exact: true }).click();
  await expect(top(page)).toHaveAttribute("data-page", "deck");
  await expect(top(page).locator("[data-figure=cards] b")).toHaveText("1");
  await expect(top(page).locator("[data-card]")).toContainText("Capital of Peru?");
});

/** Delete deck `name` as another device would; this window hasn't read it yet. */
async function deleteDeckElsewhere(page: Page, name: string): Promise<void> {
  await page.evaluate((name) => {
    const fake = (window as unknown as { kataFake: { deckNamed(n: string): string; deleteDeck(id: string): void } }).kataFake;
    fake.deleteDeck(fake.deckNamed(name));
  }, name);
}

test("adding_to_a_deck_deleted_elsewhere_says_so", async ({ page }) => {
  await newCard(page);
  await write(page, "front", "Capital of Peru?");
  await write(page, "back", "Lima");
  await deleteDeckElsewhere(page, "Capitals");
  await top(page).getByRole("button", { name: /^Add card/ }).click();
  await expect(top(page).locator("[data-editor-note]")).toHaveText("That deck has been deleted, perhaps on another device. Choose another deck.");
  // What was written stays, to add elsewhere.
  await expect(field(page, "front")).toHaveText("Capital of Peru?");
});

test("moving_a_card_into_a_deck_deleted_elsewhere_says_so", async ({ page }) => {
  const { ids } = await library(page, [["Capital of Peru?", "Lima"]]);
  await page.evaluate(async () => {
    await (window as unknown as { kataFake: Fake }).kataFake.createDeck("Rivers", null);
    window.dispatchEvent(new Event("focus"));
  });
  await editCard(page, ids[0] ?? "");
  await deleteDeckElsewhere(page, "Rivers");
  await top(page).getByLabel("Deck").selectOption({ label: "Rivers" });
  await expect(top(page).getByRole("alert")).toContainText("That deck has been deleted, perhaps on another device. Choose another deck.");
  // Choosing the deck it was in again settles it.
  await top(page).getByLabel("Deck").selectOption({ label: "Capitals" });
  await expect(top(page).locator("[data-save-state]")).toHaveText("Saved");
});

test("a_cloze_on_another_type_offers_to_make_it_a_cloze_card", async ({ page }) => {
  await newCard(page);
  await write(page, "front", "The capital of Peru is {{c1::Lima}}");
  const note = top(page).locator("[data-stray-clozes]");
  await expect(note).toContainText("Clozes only work on Cloze cards.");
  await note.getByRole("button", { name: "Make this a Cloze card" }).click();
  await expect(top(page).getByLabel("Card type")).toHaveValue("cloze");
  await expect(note).toHaveCount(0);
  // The button has gone: the writing carries on where it was.
  await expect(top(page).locator("[data-field=front] .cm-editor")).toHaveClass(/cm-focused/);
});

test("add_card_from_the_sidebar_on_home_goes_to_homes_first_deck", async ({ page }) => {
  test.skip((page.viewportSize()?.width ?? 0) < 760, "the sidebar is on wide screens");
  await library(page);
  await page.evaluate(async () => {
    await (window as unknown as { kataFake: Fake }).kataFake.createDeck("~Notes", null);
    window.dispatchEvent(new Event("focus"));
  });
  await expect(page.locator("[data-page=home] [data-deck]")).toHaveCount(2);
  const first = (await page.locator("[data-page=home] [data-deck] [data-name]").first().textContent()) ?? "";
  await page.locator("[data-sidebar]").getByRole("button", { name: "Add card" }).click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("New card");
  await expect(top(page).getByLabel("Deck").locator("option:checked")).toHaveText(first);
});

test("the_deck_menu_lists_decks_as_home_does", async ({ page }) => {
  // Home sorted by name: the library's own order, which the menu keeps.
  await page.addInitScript(() => localStorage.setItem("kata.home.sort", "name"));
  await library(page);
  await page.evaluate(async () => {
    await (window as unknown as { kataFake: Fake }).kataFake.createDeck("~Notes", null);
    window.dispatchEvent(new Event("focus"));
  });
  await expect(page.locator("[data-page=home] [data-deck]")).toHaveCount(2);
  const home = await page.locator("[data-page=home] [data-deck] [data-name]").allTextContents();
  await newCardHere(page);
  const menu = await top(page).getByLabel("Deck").locator("option").allTextContents();
  expect(menu).toEqual(home);
});

test("cmd_enter_adds_and_keeps_the_type", async ({ page }) => {
  await newCard(page);
  await top(page).getByLabel("Card type").selectOption("reversed");
  await write(page, "front", "Perro");
  await write(page, "back", "Dog");
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(top(page).locator("[data-editor-note]")).toHaveText("Added to Capitals.");
  await expect(top(page).getByLabel("Card type")).toHaveValue("reversed");
  await expect(field(page, "front")).toHaveText("");
  await expect(field(page, "back")).toHaveText("");
  // Focus is back in the first field, ready for the next card.
  await page.keyboard.type("Gato");
  await expect(field(page, "front")).toHaveText("Gato");
  const ids = await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    return (await fake.browse({ text: "", state: null, deck: null }, null, 10)).rows.map((r) => r.id);
  });
  expect(ids).toHaveLength(1);
  expect(await stored(page, ids[0] ?? "")).toMatchObject({ kind: "reversed", front: "Perro", back: "Dog" });
});

test("an_edit_saves_after_typing_stops", async ({ page }) => {
  const { ids } = await library(page, [["France", "Paris"]]);
  const id = ids[0] ?? "";
  await editCard(page, id);
  await field(page, "back").click();
  await page.keyboard.press("End");
  await page.keyboard.type(", on the Seine");
  await expect(top(page).locator("[data-save-state]")).toHaveText("Saving\u2026");
  // Still on the page: no leaving, no key, just the pause.
  await expect.poll(async () => (await stored(page, id))?.back).toBe("Paris, on the Seine");
  await expect(top(page).locator("[data-save-state]")).toHaveText("Saved");
});

test("leaving_saves", async ({ page }) => {
  const { ids } = await library(page, [["France", "Paris"]]);
  const id = ids[0] ?? "";
  await editCard(page, id);
  await field(page, "front").click();
  await page.keyboard.press("End");
  await page.keyboard.type("!");
  // Straight away, before the pause that saves.
  await top(page).getByRole("button", { name: "Back", exact: true }).click();
  await expect.poll(async () => (await stored(page, id))?.front).toBe("France!");
  // The card page beneath shows it.
  await expect(top(page).locator("[data-side=front]")).toContainText("France!");
});

test("a_change_elsewhere_asks_which_to_keep", async ({ page }) => {
  const { ids } = await library(page, [["France", "Paris"]]);
  const id = ids[0] ?? "";
  await editCard(page, id);
  await page.evaluate((id) => (window as unknown as { kataFake: Fake }).kataFake.editBack(id, "Paris, said elsewhere"), id);
  await field(page, "back").click();
  await page.keyboard.press("End");
  await page.keyboard.type(" (mine)");
  const asked = top(page).locator("[data-changed-elsewhere]");
  await expect(asked).toContainText("This card changed in another window");
  // Theirs is kept while it asks.
  expect(await stored(page, id)).toMatchObject({ front: "France", back: "Paris, said elsewhere" });
  await asked.getByRole("button", { name: "Use theirs" }).click();
  await expect(asked).toHaveCount(0);
  await expect(field(page, "front")).toHaveText("France");
  await expect(field(page, "back")).toHaveText("Paris, said elsewhere");
  // Again, keeping mine this time.
  await page.evaluate((id) => (window as unknown as { kataFake: Fake }).kataFake.editBack(id, "Paris, said again"), id);
  await field(page, "back").click();
  await page.keyboard.press("End");
  await page.keyboard.type("?");
  await asked.getByRole("button", { name: "Keep mine" }).click();
  await expect(asked).toHaveCount(0);
  await expect.poll(async () => await stored(page, id)).toMatchObject({ front: "France", back: "Paris, said elsewhere?" });
});

test("pasting_an_image_makes_a_media_file", async ({ page }) => {
  await newCard(page);
  await paste(page, "front", { files: [{ name: "chart.png", type: "image/png", bytes: PNG }] });
  await expect(field(page, "front")).toHaveText(/^!\[\]\(media\/[0-9a-f]{64}\.png\)$/);
});

test("an_svg_is_refused_with_a_reason", async ({ page }) => {
  await newCard(page);
  const svg = [...new TextEncoder().encode('<svg xmlns="http://www.w3.org/2000/svg"/>')];
  await paste(page, "front", { files: [{ name: "logo.svg", type: "image/svg+xml", bytes: svg }] });
  await expect(top(page).locator("[data-editor-note]")).toHaveText("SVG images can't go in cards yet: they can carry scripts. Use PNG, JPEG, GIF or WebP.");
  await expect(field(page, "front")).toHaveText("");
});

test("rich_text_pastes_as_plain_text", async ({ page }) => {
  await newCard(page);
  await paste(page, "front", { html: '<p style="color:red"><b>Bold</b> <a href="https://example.com/">link</a></p>', text: "Bold link" });
  await expect(field(page, "front")).toHaveText("Bold link");
  await expect(top(page).locator("[data-field=front] b, [data-field=front] a")).toHaveCount(0);
});

test("the_meter_shows_near_the_limit", async ({ page }) => {
  await newCard(page);
  const meter = top(page).locator("[data-field=back] [data-size-meter]");
  await paste(page, "back", { text: "x".repeat(199 * 1024) });
  await expect(meter).toHaveCount(0);
  await paste(page, "back", { text: "x".repeat(13 * 1024) });
  await expect(meter).toHaveText("212 KB of 256 KB");
  // Past the limit, a paste is refused whole, and says so.
  await paste(page, "back", { text: "y".repeat(50 * 1024) });
  await expect(meter).toHaveText("212 KB of 256 KB");
  await expect(top(page).locator("[data-editor-note]")).toHaveText("That would take this field past 256 KB, so it wasn't added.");
});

test("preview_shows_the_card_as_studied", async ({ page }) => {
  await newCard(page);
  await top(page).getByLabel("Card type").selectOption("cloze");
  await write(page, "front", "{{c1::Canberra::city}} is on the {{c2::Molonglo}}");
  await top(page).getByRole("button", { name: "Preview" }).click();
  const preview = top(page).locator("[data-preview]");
  await expect(preview.locator("[data-preview-front]")).toHaveText("[city] is on the Molonglo");
  await preview.getByRole("button", { name: "Show answer" }).click();
  await expect(preview.locator(".kata-cloze-shown")).toHaveText("Canberra");
  await preview.getByRole("button", { name: "Card 2" }).click();
  await expect(preview.locator("[data-preview-front]")).toHaveText("Canberra is on the […]");
  // Back to writing, the text as it was (its marks show on the line being edited).
  await top(page).getByRole("button", { name: "Preview" }).click();
  await field(page, "front").click();
  await expect(field(page, "front")).toHaveText("{{c1::Canberra::city}} is on the {{c2::Molonglo}}");
});

test("multiple_choice_options_edit_one_per_line", async ({ page }) => {
  await newCard(page);
  await top(page).getByLabel("Card type").selectOption("multiple_choice");
  await expect(top(page).locator("[data-field=back]")).toContainText("Right answer");
  await write(page, "front", "Capital of Peru?");
  await write(page, "back", "Lima");
  await write(page, "choices", "Quito");
  await page.keyboard.press("Enter");
  await page.keyboard.type("La Paz");
  await page.keyboard.press("Enter");
  await page.keyboard.press("Enter");
  await page.keyboard.type("Bogota");
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(top(page).locator("[data-editor-note]")).toHaveText("Added to Capitals.");
  const [id] = await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    return (await fake.browse({ text: "", state: null, deck: null }, null, 10)).rows.map((r) => r.id);
  });
  expect(await stored(page, id ?? "")).toMatchObject({ kind: "multiple_choice", back: "Lima", choices: ["Quito", "La Paz", "Bogota"] });
});

test("source_mode_and_the_markdown_style_are_settings", async ({ page }) => {
  await newCard(page);
  await write(page, "front", "Plain ");
  await page.keyboard.press("ControlOrMeta+b");
  await page.keyboard.type("strong");
  await field(page, "back").click();
  await left(page, "front");
  // Live preview: the marks hide once the cursor leaves the line.
  await expect(field(page, "front")).toHaveText("Plain strong");
  await page.locator("[data-place=you]").first().click();
  const editor = page.locator("[data-page=you] section[aria-labelledby=editor]");
  await editor.getByRole("button", { name: "Source mode" }).click();
  await expect(editor.getByRole("button", { name: "Source mode" })).toHaveAttribute("aria-pressed", "true");
  await editor.getByRole("group", { name: "Bold" }).getByRole("button", { name: "__" }).click();
  await page.locator("[data-place=home]").first().click();
  await newCardHere(page);
  await write(page, "front", "Plain ");
  await page.keyboard.press("ControlOrMeta+b");
  await page.keyboard.type("strong");
  await field(page, "back").click();
  await left(page, "front");
  // Source mode: every mark shows, and bold is written as chosen.
  await expect(field(page, "front")).toHaveText("Plain __strong__");
});

test("the_decks_code_language_starts_new_code_blocks", async ({ page }) => {
  const { deck } = await library(page);
  await openDeck(page);
  await top(page).getByRole("button", { name: "Deck settings" }).click();
  await expect(top(page)).toHaveAttribute("data-page", "deck-settings");
  // Settled before Back is pressed: pressed as the page lands, the press was lost on WebKit.
  await still(page);
  await top(page).getByLabel("New code blocks").selectOption("rust");
  await expect.poll(() => page.evaluate(async (deck) => {
    const fake = (window as unknown as { kataFake: { decks(day: { zone: string; now: number }): Promise<{ decks: { id: string; codeLanguage: string }[] }> } }).kataFake;
    return (await fake.decks({ zone: Intl.DateTimeFormat().resolvedOptions().timeZone, now: Date.now() })).decks.find((d) => d.id === deck)?.codeLanguage;
  }, deck)).toBe("rust");
  await top(page).getByRole("button", { name: "Back", exact: true }).click();
  await still(page);
  await top(page).getByRole("button", { name: "Add card", exact: true }).click();
  await still(page);
  await field(page, "front").click();
  await top(page).getByRole("button", { name: "Code block" }).click();
  await page.keyboard.type("let x = 1;");
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(top(page).locator("[data-editor-note]")).toHaveText("Added to Capitals.");
  const [id] = await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    return (await fake.browse({ text: "", state: null, deck: null }, null, 10)).rows.map((r) => r.id);
  });
  expect((await stored(page, id ?? ""))?.front).toBe("```rust\nlet x = 1;\n```");
});

test("the_toolbar_changes_a_blocks_language_from_the_keyboard", async ({ page }) => {
  await newCard(page);
  await field(page, "front").click();
  await page.keyboard.press("ControlOrMeta+Shift+K");
  await page.keyboard.type("x = 1");
  const tools = top(page).getByRole("toolbar", { name: "Formatting" });
  await tools.getByRole("button", { name: "Code language" }).click();
  const menu = page.getByRole("menu", { name: "Code language" });
  await expect(menu.getByRole("menuitemradio", { name: "Plain text" })).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await expect(menu.getByRole("menuitemradio", { name: "Python" })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(menu).toHaveCount(0);
  // Back in the field, where it was.
  await page.keyboard.type("0");
  await page.keyboard.press("ControlOrMeta+Enter");
  const [id] = await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    return (await fake.browse({ text: "", state: null, deck: null }, null, 10)).rows.map((r) => r.id);
  });
  expect((await stored(page, id ?? ""))?.front).toBe("```python\nx = 10\n```");
});

test("add_card_from_the_sidebar_goes_to_the_open_deck", async ({ page }) => {
  test.skip((page.viewportSize()?.width ?? 0) < 760, "the sidebar is on wide screens");
  await library(page);
  await page.evaluate(async () => {
    await (window as unknown as { kataFake: Fake }).kataFake.createDeck("Rivers", null);
    window.dispatchEvent(new Event("focus"));
  });
  await openDeck(page);
  await page.locator("[data-sidebar]").getByRole("button", { name: "Add card" }).click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("New card");
  await expect(top(page).getByLabel("Deck")).toHaveValue(await page.evaluate(() => (window as unknown as { kataFake: { deckNamed(n: string): string } }).kataFake.deckNamed("Capitals")));
});

test("a_keystroke_in_a_big_card_shows_within_a_frame", async ({ page, browserName }) => {
  test.skip(browserName !== "chromium", "timed on Chromium only");
  // Review focus 5: a 2,000-line code block with 200 clozes, and 50 maths spans.
  const maths = Array.from({ length: 50 }, (_, i) => `$x_{${String(i)}}^2$`).join(" ");
  const code = Array.from({ length: 2000 }, (_, i) => (i % 10 === 0 ? `value_${String(i)} = {{c${String((i / 10) % 9 + 1)}::compute(${String(i)})}}` : `value_${String(i)} = value_${String(i - 1)} + ${String(i)}`));
  const front = `Maths: ${maths}\n\n\`\`\`python\n${code.join("\n")}\n\`\`\``;
  const { ids } = await library(page, [[front, "Back"]]);
  await editCard(page, ids[0] ?? "");
  await field(page, "front").click();
  // Into the code, near its end.
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("End");
  await page.evaluate(() => {
    const content = document.querySelector("[data-page][data-top] [data-field=front] .cm-content");
    const times: number[] = [];
    let start = 0;
    document.addEventListener("keydown", () => (start = performance.now()), { capture: true });
    new MutationObserver(() => {
      if (start > 0) {
        // Layout as well as the change itself.
        content?.getBoundingClientRect();
        times.push(performance.now() - start);
        start = 0;
      }
    }).observe(content ?? document.body, { subtree: true, childList: true, characterData: true });
    // And from the key to the paint that shows it, as the browser times it (in 8 ms steps; only those of 16 ms or more are reported).
    const painted: number[] = [];
    new PerformanceObserver((list) => {
      for (const entry of list.getEntries()) {
        if (["keydown", "keypress", "input"].includes(entry.name)) {
          painted.push(entry.duration);
        }
      }
    }).observe({ type: "event", durationThreshold: 16 } as PerformanceObserverInit);
    (window as unknown as { keyTimes: number[]; paintTimes: number[] }).keyTimes = times;
    (window as unknown as { keyTimes: number[]; paintTimes: number[] }).paintTimes = painted;
  });
  for (const char of "  # a comment typed here") {
    await page.keyboard.press(char === " " ? "Space" : char);
  }
  // A frame for the last key's report.
  await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
  const { keyTimes: times, paintTimes } = await page.evaluate(() => {
    const { keyTimes, paintTimes } = window as unknown as { keyTimes: number[]; paintTimes: number[] };
    return { keyTimes, paintTimes };
  });
  expect(times.length).toBeGreaterThanOrEqual(20);
  const middle = (list: number[]) => [...list].sort((a, b) => a - b)[Math.floor(list.length / 2)] ?? Infinity;
  const median = middle(times);
  const slowestPaint = Math.max(0, ...paintTimes);
  console.log(`keystroke ms: median ${median.toFixed(2)}, slowest ${Math.max(...times).toFixed(2)}; to paint: ${String(paintTimes.length)} key events at 16 ms or more, slowest ${String(slowestPaint)}`);
  // The key's own work fits in a frame,
  expect(median).toBeLessThan(16.7);
  // and every key shows by the next frame or the one after (a key arriving mid-frame waits for the next).
  expect(slowestPaint).toBeLessThanOrEqual(32);
});

test("a_big_card_opens_to_edit_within_100ms", async ({ page, browserName }) => {
  test.skip(browserName !== "chromium", "timed on Chromium only");
  await page.emulateMedia({ reducedMotion: "reduce" });
  const code = Array.from({ length: 2000 }, (_, i) => `value_${String(i)} = {{c${String((i % 9) + 1)}::${String(i)}}}`);
  const { ids } = await library(page, [[`\`\`\`python\n${code.join("\n")}\n\`\`\``, "Back"]]);
  const id = ids[0] ?? "";
  await openDeck(page);
  await top(page).locator(`[data-card="${id}"]`).click();
  await expect(top(page)).toHaveAttribute("data-page", "card");
  const took = await page.evaluate(
    () =>
      new Promise<number>((resolve) => {
        const edit = [...document.querySelectorAll<HTMLButtonElement>("[data-page][data-top] button")].find((b) => b.textContent === "Edit");
        const begun = performance.now();
        const watch = new MutationObserver(() => {
          const content = document.querySelector("[data-page][data-top] [data-field=front] .cm-line");
          if (content) {
            watch.disconnect();
            content.getBoundingClientRect();
            resolve(performance.now() - begun);
          }
        });
        watch.observe(document.body, { subtree: true, childList: true });
        edit?.click();
      }),
  );
  console.log(`open to edit ms: ${took.toFixed(1)}`);
  expect(took).toBeLessThan(100);
});

test("typed_spaces_stay_plain_spaces_under_the_apps_content_policy", async ({ page }) => {
  await newCard(page);
  await field(page, "front").click();
  // The editor's own styles apply, though the policy refuses inline style tags.
  expect(await field(page, "front").evaluate((el) => getComputedStyle(el).whiteSpace)).not.toBe("normal");
  await page.keyboard.type("one two ");
  await top(page).getByRole("button", { name: "Code block" }).click();
  for (let i = 0; i < 8; i += 1) {
    await page.keyboard.type(`let x${String(i)} = ${String(i)};`);
    await page.keyboard.press("Enter");
  }
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(top(page).locator("[data-editor-note]")).toHaveText("Added to Capitals.");
  const [id] = await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    return (await fake.browse({ text: "", state: null, deck: null }, null, 10)).rows.map((r) => r.id);
  });
  const front = (await stored(page, id ?? ""))?.front ?? "";
  expect([...front].filter((c) => c === "\u00a0")).toEqual([]);
  expect(front).toContain("let x7 = 7;");
});

/** Click into `text` in field `name`, then press the toolbar's Format. */
async function formatAt(page: Page, name: string, text: string): Promise<void> {
  await field(page, name).locator(".cm-line", { hasText: text }).first().click();
  // The toolbar's Format, or on a phone the tool row's.
  await top(page).locator("[data-tool=format]").filter({ visible: true }).click();
}

test("python_go_and_javascript_format_on_the_device", async ({ page }) => {
  const front = ["```python", "def f( a ):", "  return {{c1::a}}", "```", "```go", "func main(){", "x:=1", "}", "```", "```js", "const   x={a:1}", "```"].join("\n");
  const { ids } = await library(page, [[front, "b"]]);
  await editCard(page, ids[0] ?? "");
  const note = top(page).locator("[data-editor-note]");
  await formatAt(page, "front", "def f");
  await expect(note).toHaveText("Formatted. Undo puts it back.");
  await formatAt(page, "front", "func main");
  await expect(note).toHaveText("Formatted. Undo puts it back.");
  await formatAt(page, "front", "const");
  await expect(note).toHaveText("Formatted. Undo puts it back.");
  // "Saved" may still be the earlier format's, so wait for the last one to land.
  await expect
    .poll(async () => (await stored(page, ids[0] ?? ""))?.front)
    .toBe(["```python", "def f(a):", "    return {{c1::a}}", "```", "```go", "func main() {", "\tx := 1", "}", "```", "```js", "const x = { a: 1 };", "```"].join("\n"));
});

test("python_formatting_never_breaks_a_string_around_a_cloze", async ({ page }) => {
  const front = ["```python", "x = 'say {{c1::\"hi\"}}'", "```", "```python", "y = '''Say {{c1::\"hi\"}} to them'''", "```"].join("\n");
  const { ids } = await library(page, [[front, "b"]]);
  await editCard(page, ids[0] ?? "");
  const note = top(page).locator("[data-editor-note]");
  // ruff would turn the quotes to the one the answer holds.
  await formatAt(page, "front", "x = ");
  await expect(note).toHaveText("Kata couldn't confirm the format keeps what the code does with its clozes shown, so nothing changed.");
  // In triple quotes the answer's quotes don't end the string, so it formats.
  await formatAt(page, "front", "y = ");
  await expect(note).toHaveText("Formatted. Undo puts it back.");
  await expect(top(page).locator("[data-save-state]")).toHaveText("Saved");
  expect((await stored(page, ids[0] ?? ""))?.front).toBe(["```python", "x = 'say {{c1::\"hi\"}}'", "```", "```python", 'y = """Say {{c1::"hi"}} to them"""', "```"].join("\n"));
});

test("format_width_is_a_setting", async ({ page }) => {
  const call = "someFunction(argumentNumberOne, argumentNumberTwo, argumentNumberThree);";
  const { ids } = await library(page, [["```js\n" + call + "\n```", "b"]]);
  await page.locator("[data-place=you]").first().click();
  const width = page.locator("[data-page=you] section[aria-labelledby=editor]").getByRole("group", { name: "Format code to fit" });
  await expect(width.getByRole("button", { name: "60" })).toHaveAttribute("aria-pressed", "true");
  await width.getByRole("button", { name: "80" }).click();
  await expect(width.getByRole("button", { name: "80" })).toHaveAttribute("aria-pressed", "true");
  await page.locator("[data-place=home]").first().click();
  await editCard(page, ids[0] ?? "");
  await formatAt(page, "front", "someFunction");
  await expect(top(page).locator("[data-editor-note]")).toHaveText("Already formatted.");
});

const CLANG = "https://cdn.jsdelivr.net/npm/@wasm-fmt/clang-format@23.1.6/clang-format.wasm";

test("clang_downloads_once_after_asking", async ({ page }) => {
  let downloads = 0;
  const wasm = readFileSync(fileURLToPath(import.meta.resolve("@wasm-fmt/clang-format/clang-format.wasm")));
  await page.route(CLANG, (route) => {
    downloads += 1;
    return route.fulfill({ body: wasm, contentType: "application/wasm" });
  });
  const front = ["```cpp", "int main(){return 0;}", "```", "```java", "class A{int b(){return 1;}}", "```"].join("\n");
  const { ids } = await library(page, [[front, "b"]]);
  await editCard(page, ids[0] ?? "");
  await formatAt(page, "front", "int main");
  const question = top(page).locator("[data-format-question]");
  await expect(question).toContainText("Download the C, C++ and Java formatter (2.6 MB)?");
  await expect(question.getByRole("button", { name: "Download" })).toBeFocused();
  await question.getByRole("button", { name: "Download" }).click();
  const note = top(page).locator("[data-editor-note]");
  await expect(note).toHaveText("Formatted. Undo puts it back.");
  await formatAt(page, "front", "class A");
  await expect(note).toHaveText("Formatted. Undo puts it back.");
  await expect(question).toHaveCount(0);
  expect(downloads).toBe(1);
  await expect(top(page).locator("[data-save-state]")).toHaveText("Saved");
  const saved = (await stored(page, ids[0] ?? ""))?.front ?? "";
  expect(saved).toContain("int main() { return 0; }");
  // Java at its 4-space indent, in clang-format's Google style.
  expect(saved).toContain("class A {\n    int b() {\n        return 1;\n    }\n}");
});

test("a_wrong_download_is_refused_and_not_now_re_indents", async ({ page }) => {
  await page.route(CLANG, (route) => route.fulfill({ body: Buffer.from("not the formatter"), contentType: "application/wasm" }));
  const { ids } = await library(page, [["```cpp\nint main() {\nreturn 0;\n}\n```", "b"]]);
  await editCard(page, ids[0] ?? "");
  const question = top(page).locator("[data-format-question]");
  const note = top(page).locator("[data-editor-note]");
  await formatAt(page, "front", "return");
  await question.getByRole("button", { name: "Download" }).click();
  await expect(note).toHaveText("The download wasn't the expected file, so it wasn't kept. Re-indented instead.");
  await expect(field(page, "front")).toContainText("    return 0;");
  // Asked again (the last try failed); this time, not now.
  await page.keyboard.press("ControlOrMeta+z");
  await formatAt(page, "front", "return");
  await question.getByRole("button", { name: "Not now" }).click();
  await expect(note).toHaveText("The C, C++ and Java formatter isn't downloaded. Re-indented instead.");
  // Not asked again this run.
  await page.keyboard.press("ControlOrMeta+z");
  await formatAt(page, "front", "return");
  await expect(note).toHaveText("The C, C++ and Java formatter isn't downloaded. Re-indented instead.");
  await expect(question).toHaveCount(0);
});

test("prose_is_in_the_text_font_and_code_in_the_code_font", async ({ page }) => {
  await newCard(page);
  await write(page, "front", "Plain words and **strong**");
  await page.keyboard.press("Enter");
  await page.keyboard.press("ControlOrMeta+Shift+K");
  await page.keyboard.type("let x = 1;");
  const font = (text: string) => field(page, "front").locator(".cm-line", { hasText: text }).evaluate((line) => getComputedStyle(line).fontFamily);
  expect(await font("Plain words")).not.toMatch(/mono/i);
  // The Markdown shows as it reads: bold is bold, and a code block is a panel.
  const strong = field(page, "front").locator(".kata-editor-strong").first();
  expect(Number(await strong.evaluate((el) => getComputedStyle(el).fontWeight))).toBeGreaterThanOrEqual(600);
  const panel = await field(page, "front").locator(".cm-line", { hasText: "let x = 1;" }).evaluate((line) => getComputedStyle(line).backgroundColor);
  const prose = await field(page, "front").locator(".cm-line", { hasText: "Plain words" }).evaluate((line) => getComputedStyle(line).backgroundColor);
  expect(panel).not.toBe(prose);
  expect(await font("let x = 1;")).toMatch(/mono/i);
});

test("code_in_a_field_takes_the_colours_a_card_gives_it", async ({ page }) => {
  await newCard(page);
  await write(page, "front", "Words");
  await page.keyboard.press("Enter");
  await page.keyboard.type("```rust");
  await page.keyboard.press("Enter");
  await page.keyboard.type("let x = 1;");
  const keyword = field(page, "front").locator(".tok-keyword", { hasText: "let" });
  await expect(keyword).toBeVisible();
  const colour = (el: Element) => getComputedStyle(el).color;
  const line = field(page, "front").locator(".cm-line", { hasText: "let x = 1;" });
  expect(await keyword.evaluate(colour)).not.toBe(await line.evaluate(colour));
});

test("leaving_with_a_move_into_a_deleted_deck_unsaved_asks_first", async ({ page }) => {
  const { ids } = await library(page, [["France", "Paris"]]);
  const id = ids[0] ?? "";
  await page.evaluate(async () => {
    await (window as unknown as { kataFake: Fake }).kataFake.createDeck("Rivers", null);
    window.dispatchEvent(new Event("focus"));
  });
  await editCard(page, id);
  await page.evaluate(() => {
    const fake = (window as unknown as { kataFake: { deckNamed(n: string): string; deleteDeck(id: string): void } }).kataFake;
    fake.deleteDeck(fake.deckNamed("Rivers"));
  });
  await field(page, "back").click();
  await page.keyboard.press("End");
  await page.keyboard.type(" (capital)");
  await top(page).getByLabel("Deck").selectOption({ label: "Rivers" });
  await expect(top(page).getByRole("alert")).toContainText("That deck has been deleted");
  await top(page).getByRole("button", { name: "Back", exact: true }).click();
  // The typing isn't saved either: the page stays and says why.
  await expect(top(page).locator("[data-leave-held]")).toContainText("isn't saved: choose another deck first.");
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("Edit card");
});

test("leaving_with_a_change_elsewhere_unresolved_asks_first", async ({ page }) => {
  const { ids } = await library(page, [["France", "Paris"]]);
  const id = ids[0] ?? "";
  await editCard(page, id);
  await page.evaluate((id) => (window as unknown as { kataFake: Fake }).kataFake.editBack(id, "Paris, said elsewhere"), id);
  await field(page, "back").click();
  await page.keyboard.press("End");
  await page.keyboard.type(" (mine)");
  await expect(top(page).locator("[data-changed-elsewhere]")).toBeVisible();
  await top(page).getByRole("button", { name: "Back", exact: true }).click();
  // The page stays, says why, and keeps what was typed.
  const held = top(page).locator("[data-leave-held]");
  await expect(held).toContainText("isn't saved");
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("Edit card");
  await expect(field(page, "back")).toHaveText("Paris (mine)");
  await held.getByRole("button", { name: "Leave without saving" }).click();
  await expect(top(page)).toHaveAttribute("data-page", "card");
  expect(await stored(page, id)).toMatchObject({ front: "France", back: "Paris, said elsewhere" });
});

test("a_card_another_app_asks_to_show_waits_while_an_edit_is_held", async ({ page }) => {
  const { ids } = await library(page, [["France", "Paris"], ["Spain", "Madrid"]]);
  const [id, other] = [ids[0] ?? "", ids[1] ?? ""];
  await editCard(page, id);
  await page.evaluate((id) => (window as unknown as { kataFake: Fake }).kataFake.editBack(id, "Paris, said elsewhere"), id);
  await field(page, "back").click();
  await page.keyboard.press("End");
  await page.keyboard.type(" (mine)");
  await expect(top(page).locator("[data-changed-elsewhere]")).toBeVisible();
  await page.evaluate((other) => (window as unknown as { kataFake: Fake }).kataFake.browseAsked("", other), other);
  // The editor stays on top, its choices usable, until it is let go.
  const held = top(page).locator("[data-leave-held]");
  await expect(held).toContainText("isn't saved");
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("Edit card");
  await held.getByRole("button", { name: "Leave without saving" }).click();
  await expect(top(page)).toHaveAttribute("data-page", "card");
  await expect(top(page)).toContainText("Spain");
});

test("a_deck_from_the_sidebar_waits_while_an_edit_is_held", async ({ page }) => {
  test.skip((page.viewportSize()?.width ?? 0) < 760, "the sidebar is on wide screens");
  const { ids } = await library(page, [["France", "Paris"]]);
  const id = ids[0] ?? "";
  await editCard(page, id);
  await page.evaluate((id) => (window as unknown as { kataFake: Fake }).kataFake.editBack(id, "Paris, said elsewhere"), id);
  await field(page, "back").click();
  await page.keyboard.press("End");
  await page.keyboard.type(" (mine)");
  await expect(top(page).locator("[data-changed-elsewhere]")).toBeVisible();
  await page.locator("[data-sidebar]").locator("button.deck", { hasText: "Capitals" }).click();
  // Nothing opens over the editor: it stays on top and says why.
  await expect(top(page)).toHaveAttribute("data-page", "editor");
  const held = top(page).locator("[data-leave-held]");
  await expect(held).toContainText("isn't saved");
  // Leaving anyway ends on the deck asked for.
  await held.getByRole("button", { name: "Leave without saving" }).click();
  await expect(top(page)).toHaveAttribute("data-page", "deck");
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("Capitals");
});

test("undo_survives_preview_and_a_type_change", async ({ page }) => {
  await newCard(page);
  await write(page, "front", "Typed before Preview");
  await top(page).getByRole("button", { name: "Preview" }).click();
  await expect(top(page).locator("[data-preview]")).toBeVisible();
  await top(page).getByRole("button", { name: "Preview" }).click();
  await field(page, "front").click();
  await page.keyboard.press("ControlOrMeta+z");
  await expect(field(page, "front")).toHaveText("");
  await write(page, "front", "Typed before the type");
  await top(page).getByRole("combobox", { name: "Card type" }).selectOption("cloze");
  // The field is the same one, named for the new type.
  await expect(field(page, "front")).toHaveAttribute("aria-label", "Text");
  await field(page, "front").click();
  await page.keyboard.press("ControlOrMeta+z");
  await expect(field(page, "front")).toHaveText("");
});

test("cells_copied_with_a_picture_paste_as_text", async ({ page }) => {
  await newCard(page);
  // A spreadsheet puts the cells as text and a picture of them on the clipboard.
  await paste(page, "front", { text: "Capital of Peru?\tLima\n", files: [{ name: "cells.png", type: "image/png", bytes: PNG }] });
  await expect(field(page, "front")).toContainText("Capital of Peru?");
  await expect(field(page, "front")).not.toContainText("media/");
  // A file copied in Finder carries its name as text: still the image.
  await paste(page, "back", { text: "chart.png", files: [{ name: "chart.png", type: "image/png", bytes: PNG }] });
  await expect(field(page, "back")).toHaveText(/^!\[\]\(media\/[0-9a-f]{64}\.png\)$/);
});

test("a_card_deleted_elsewhere_is_added_again_once", async ({ page }) => {
  const { ids } = await library(page, [["France", "Paris"]]);
  const id = ids[0] ?? "";
  await editCard(page, id);
  await page.evaluate((id) => (window as unknown as { kataFake: Fake }).kataFake.deleteCard(id), id);
  await field(page, "front").click();
  await page.keyboard.press("End");
  await page.keyboard.type(" (mine)");
  const gone = top(page).locator("[data-card-gone]");
  await gone.getByRole("button", { name: "Add it as a new card" }).click();
  // Saved as a new card: the page closes, nothing held.
  await expect(top(page)).not.toHaveAttribute("data-page", "editor");
  const fronts = await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    const rows = (await fake.browse({ text: "", state: null, deck: null }, null, 10)).rows;
    return Promise.all(rows.map(async (r) => (await fake.cardForEdit(r.id))?.front));
  });
  expect(fronts).toEqual(["France (mine)"]);
});

test("leaving_while_a_card_is_added_again_waits_until_it_is_in", async ({ page }) => {
  const { ids } = await library(page, [["France", "Paris"]]);
  const id = ids[0] ?? "";
  await editCard(page, id);
  await page.evaluate((id) => (window as unknown as { kataFake: Fake }).kataFake.deleteCard(id), id);
  await field(page, "front").click();
  await page.keyboard.press("End");
  await page.keyboard.type(" (mine)");
  const gone = top(page).locator("[data-card-gone]");
  await expect(gone).toBeVisible();
  await page.evaluate(() => {
    const fake = (window as unknown as { kataFake: { slowWrites(ms: number): void; failWrites(f: boolean): void } }).kataFake;
    fake.slowWrites(1_000);
    fake.failWrites(true);
  });
  await gone.getByRole("button", { name: "Add it as a new card" }).click();
  // Left while the add is on its way, and the add then fails: what was typed is still here.
  await top(page).getByRole("button", { name: "Back", exact: true }).click();
  await expect(top(page).getByText("Kata couldn't add this card. Try again.")).toBeVisible();
  await expect(top(page)).toHaveAttribute("data-page", "editor");
  await expect(field(page, "front")).toContainText("France (mine)");
});

test("an_edit_is_saved_at_once_when_the_app_goes_to_the_background", async ({ page }) => {
  const { ids } = await library(page, [["France", "Paris"]]);
  const id = ids[0] ?? "";
  await editCard(page, id);
  await field(page, "front").click();
  await page.keyboard.press("End");
  await page.keyboard.type("!");
  // A phone closes an app from the background: the change can't wait half a second.
  await page.evaluate(() => {
    Object.defineProperty(document, "visibilityState", { value: "hidden", configurable: true });
    document.dispatchEvent(new Event("visibilitychange"));
  });
  await expect.poll(async () => (await stored(page, id))?.front, { timeout: 250, intervals: [25] }).toBe("France!");
});

test("typing_while_a_card_is_added_starts_the_next", async ({ page }) => {
  await newCard(page);
  await write(page, "front", "Perro");
  await write(page, "back", "Dog");
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.slowWrites(600));
  await field(page, "front").click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.press("ControlOrMeta+Enter");
  // Typed before the add is written: the start of the next card.
  await page.keyboard.type("Gato");
  await expect(top(page).locator("[data-editor-note]")).toHaveText("Added to Capitals.");
  await expect(field(page, "front")).toHaveText("Gato");
  await expect(field(page, "back")).toHaveText("");
  // And the cursor is after it, to carry on.
  await page.keyboard.type("s");
  await expect(field(page, "front")).toHaveText("Gatos");
  const fronts = await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    const rows = (await fake.browse({ text: "", state: null, deck: null }, null, 10)).rows;
    return Promise.all(rows.map(async (r) => (await fake.cardForEdit(r.id))?.front));
  });
  expect(fronts).toEqual(["Perro"]);
});

test("a_closed_code_block_has_no_empty_line_at_its_foot", async ({ page }) => {
  await newCard(page);
  await write(page, "front", "```js\nlet x = 1;\n```\nAfter the code");
  const end = field(page, "front").locator(".cm-line.kata-editor-code-end");
  const height = async () => (await end.boundingBox())?.height ?? 0;
  const prose = (await field(page, "front").locator(".cm-line", { hasText: "After the code" }).boundingBox())?.height ?? 0;
  // At rest the fence is hidden, and its line is only the panel's foot.
  expect(await height()).toBeLessThan(prose * 0.6);
  // Editing the block shows the fence on a whole line.
  await field(page, "front").locator(".cm-line", { hasText: "let x = 1;" }).click();
  await expect(end).toContainText("```");
  expect(await height()).toBeGreaterThan(prose * 0.6);
});

test("extra_typed_while_a_card_is_added_stays_in_view", async ({ page }) => {
  await newCard(page);
  await write(page, "front", "Perro");
  await write(page, "back", "Dog");
  await top(page).locator("details.more summary").click();
  await write(page, "extra", "Spanish");
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.slowWrites(600));
  await field(page, "extra").click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.press("ControlOrMeta+Enter");
  await page.keyboard.type(" noun");
  await expect(top(page).locator("[data-editor-note]")).toHaveText("Added to Capitals.");
  // Kept for the next card, so it shows: More stays open.
  await expect(field(page, "extra")).toBeVisible();
  await expect(field(page, "extra")).toHaveText(" noun");
});

test("typing_on_in_back_while_a_card_is_added_stays_in_back", async ({ page }) => {
  await newCard(page);
  await write(page, "front", "Perro");
  await write(page, "back", "Dog");
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.slowWrites(600));
  await field(page, "back").click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.press("ControlOrMeta+Enter");
  await page.keyboard.type("Ca");
  await expect(top(page).locator("[data-editor-note]")).toHaveText("Added to Capitals.");
  // The rest of the word goes where it started, not into Front.
  await page.keyboard.type("t");
  await expect(field(page, "back")).toHaveText("Cat");
  await expect(field(page, "front")).toHaveText("");
});

test("an_image_pasted_just_before_add_goes_in_the_card", async ({ page }) => {
  await newCard(page);
  await write(page, "front", "Chart");
  await write(page, "back", "See:");
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.slowWrites(300));
  await field(page, "back").click();
  await page.keyboard.press("ControlOrMeta+End");
  await paste(page, "back", { files: [{ name: "chart.png", type: "image/png", bytes: PNG }] });
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(top(page).locator("[data-editor-note]")).toHaveText("Added to Capitals.");
  const backs = await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    const rows = (await fake.browse({ text: "", state: null, deck: null }, null, 10)).rows;
    return Promise.all(rows.map(async (r) => (await fake.cardForEdit(r.id))?.back));
  });
  expect(backs).toHaveLength(1);
  expect(backs[0]).toMatch(/^See:!\[\]\(media\/[0-9a-f]{64}\.png\)$/);
  // Nothing of it is left for the next card.
  await expect(field(page, "back")).toHaveText("");
});

test("an_image_pasted_while_a_card_is_added_starts_the_next_card", async ({ page }) => {
  await newCard(page);
  await write(page, "front", "Chart");
  await write(page, "back", "See:");
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.slowWrites(300));
  await field(page, "back").click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.press("ControlOrMeta+Enter");
  // After Add, while the card is being written: lands once the fields have cleared.
  await paste(page, "back", { files: [{ name: "chart.png", type: "image/png", bytes: PNG }] });
  await expect(top(page).locator("[data-editor-note]")).toHaveText("Added to Capitals.");
  await write(page, "front", "Chart 2");
  await page.keyboard.press("ControlOrMeta+Enter");
  const cards = () =>
    page.evaluate(async () => {
      const fake = (window as unknown as { kataFake: Fake }).kataFake;
      const rows = (await fake.browse({ text: "", state: null, deck: null }, null, 10)).rows;
      return (await Promise.all(rows.map((r) => fake.cardForEdit(r.id)))).map((c) => `${c?.front ?? ""} / ${c?.back ?? ""}`).sort();
    });
  await expect.poll(async () => (await cards()).length).toBe(2);
  const backs = await cards();
  expect(backs[0]).toBe("Chart / See:");
  expect(backs[1]).toMatch(/^Chart 2 \/ !\[\]\(media\/[0-9a-f]{64}\.png\)$/);
});

test("leaving_waits_for_an_image_still_being_kept", async ({ page }) => {
  const { ids } = await library(page, [["Chart", "See:"]]);
  const id = ids[0] ?? "";
  await editCard(page, id);
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.slowWrites(300));
  await field(page, "back").click();
  await page.keyboard.press("ControlOrMeta+End");
  await paste(page, "back", { files: [{ name: "chart.png", type: "image/png", bytes: PNG }] });
  // Straight away, before the image is kept.
  await top(page).getByRole("button", { name: "Back", exact: true }).click();
  await expect(top(page)).toHaveAttribute("data-page", "card");
  await expect.poll(async () => (await stored(page, id))?.back, { timeout: 5000 }).toMatch(/^See:!\[\]\(media\/[0-9a-f]{64}\.png\)$/);
});

test("try_again_while_answers_still_cant_be_saved_keeps_focus_on_it", async ({ page }) => {
  const { ids } = await library(page, [["Capital of Peru?", "Lima"]]);
  const id = ids[0] ?? "";
  await page.evaluate(async (card) => {
    const fake = (window as unknown as { kataFake: { failWrites(f: boolean): void; review(p: { card: string; key: string }, g: string, m: string, ms: number): Promise<unknown> } }).kataFake;
    fake.failWrites(true);
    await fake.review({ card, key: "front" }, "good", "flip", 1_000);
  }, id);
  await editCard(page, id);
  await page.evaluate(() => {
    (window as unknown as { kataFake: { slowWrites(ms: number): void } }).kataFake.slowWrites(300);
  });
  const again = top(page).getByRole("button", { name: "Try again" });
  await again.focus();
  await page.keyboard.press("Enter");
  // While it saves it says so, still able to hold focus.
  await expect(again).toHaveAttribute("aria-disabled", "true");
  await expect(again).toBeEnabled();
  // Failed again, frames later: focus stays on Try again, never falls to the page.
  await expect(again).not.toHaveAttribute("aria-disabled");
  await expect(top(page)).toContainText("1 answer isn't saved yet.");
  await expect(again).toBeFocused();
});
