// SPDX-License-Identifier: AGPL-3.0-or-later
// Making a picture card on the real page: drawing, moving, sizing, joining
// and undoing its boxes by hand and by keyboard, zooming while it's drawn
// on, and what the card then holds.
import { expect, test, type Locator, type Page } from "@playwright/test";
import { CELL, near, pinch, serveCell, still, within } from "./picture-media";

interface Fake {
  addMedia(bytes: Uint8Array): Promise<string>;
  addCards(deck: string, cards: unknown[]): Promise<string[]>;
  createDeck(name: string, collection: null): Promise<string>;
  addCard(deck: string, kind: string, front: string, back: string): string;
  cardForEdit(id: string): Promise<{ kind: string; front: string; back: string; seen: string } | null>;
  editCard(id: string, seen: string, edit: { front: string }): Promise<unknown>;
  browse(query: { text: string; deck: string | null }, after: null, limit: number): Promise<{ rows: { id: string }[] }>;
  review(prompt: { card: string; key: string }, grade: string, mode: string, durationMs: number): Promise<unknown>;
}

const top = (page: Page): Locator => page.locator("[data-page][data-top]");
const sheet = (page: Page) => top(page).locator("[data-picture-sheet]");
const boxes = (page: Page) => sheet(page).locator("[data-box]");
const names = (page: Page) => top(page).locator("[data-question] input");
const undo = (page: Page) => top(page).getByRole("button", { name: "Undo" });

async function open(page: Page, front?: string, studied: string[] = []): Promise<void> {
  await serveCell(page);
  await page.goto("/?library=empty");
  await page.waitForFunction(() => "kataFake" in window);
  await page.evaluate(
    async ({ front, studied }) => {
      const fake = (window as unknown as { kataFake: Fake }).kataFake;
      const deck = await fake.createDeck("Plant cells", null);
      if (front !== undefined) {
        const card = fake.addCard(deck, "picture", front, "");
        for (const key of studied) await fake.review({ card, key }, "good", "flip", 1000);
      }
      window.dispatchEvent(new Event("focus"));
    },
    { front, studied },
  );
  await page.locator("[data-page=home] [data-deck]").first().click();
  await still(page);
}

async function pick(page: Page, button: string): Promise<void> {
  const choosing = page.waitForEvent("filechooser");
  await top(page).getByRole("button", { name: button }).filter({ visible: true }).click();
  await (await choosing).setFiles({ name: "cell.svg", mimeType: "image/svg+xml", buffer: CELL });
}

/** Once the picture is read, and so has the size it stays. */
async function settled(page: Page): Promise<void> {
  await expect(top(page).locator("[data-picture]")).toHaveClass(/sized/);
  await still(page);
}

/** A new picture card, its picture chosen. */
async function newPicture(page: Page): Promise<void> {
  await open(page);
  await top(page).getByRole("button", { name: "Add card", exact: true }).click();
  await still(page);
  await top(page).getByLabel("Card type").selectOption("picture");
  await pick(page, "Choose a picture");
  await settled(page);
}

async function drag(page: Page, from: [number, number], to: [number, number]): Promise<void> {
  const at = await sheet(page).boundingBox();
  if (!at) throw new Error("no picture");
  const point = ([x, y]: [number, number]) => [at.x + (x / 100) * at.width, at.y + (y / 100) * at.height] as const;
  await page.mouse.move(...point(from));
  await page.mouse.down();
  await page.mouse.move(...point(to), { steps: 4 });
  await page.mouse.up();
}

/** The one card's front as the core has it, once it is written. */
function front(page: Page): Promise<string> {
  return page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    const { rows } = await fake.browse({ text: "", deck: null }, null, 10);
    return (await fake.cardForEdit(rows[0]?.id ?? ""))?.front ?? "";
  });
}

test("a_card_is_made_by_dragging_over_its_labels", async ({ page }) => {
  await newPicture(page);
  await top(page).locator("[data-field=front] .cm-content").fill("What is this part?");
  await drag(page, [4, 27], [17, 33]);
  near(await within(boxes(page).first(), sheet(page)), [4, 27, 13, 6]);
  await names(page).last().fill("Nucleus: the core");
  // Done with the names: a phone's tools come back as its keyboard goes.
  await names(page).last().press("Enter");
  await top(page).getByRole("button", { name: "Oval" }).click();
  await drag(page, [94, 58], [82, 48]);
  near(await within(boxes(page).nth(1), sheet(page)), [82, 48, 12, 10]);
  await top(page).getByRole("button", { name: "Add card" }).click();
  await expect(top(page).locator("[data-editor-note]")).toHaveText("Added to Plant cells.");
  // Clear for the next, still a picture card.
  await expect(top(page).getByRole("button", { name: "Choose a picture" })).toBeVisible();
  await expect(top(page).getByLabel("Card type")).toHaveValue("picture");
  expect(await front(page)).toMatch(
    /^What is this part\?\n\n!\[\]\(media\/[0-9a-f]{64}\.svg\)\n\n\{\{c1::image-occlusion:rect:left=[\d.]+:top=[\d.]+:width=[\d.]+:height=[\d.]+:name=Nucleus\\: the core:oi=1\}\}\n\{\{c2::image-occlusion:ellipse:left=[\d.]+:top=[\d.]+:rx=[\d.]+:ry=[\d.]+:oi=1\}\}$/,
  );
});

test("a_card_with_nothing_to_ask_says_what_it_needs", async ({ page }) => {
  await newPicture(page);
  await top(page).getByRole("button", { name: "Add card" }).click();
  await expect(top(page).locator("[data-editor-note]")).toHaveText("Cover a part of the picture first.");
});

test("a_box_is_moved_sized_and_put_back", async ({ page }) => {
  await newPicture(page);
  await drag(page, [20, 20], [40, 40]);
  await drag(page, [30, 30], [50, 60]);
  near(await within(boxes(page).first(), sheet(page)), [40, 50, 20, 20]);
  // From its corner.
  await drag(page, [60, 70], [70, 80]);
  near(await within(boxes(page).first(), sheet(page)), [40, 50, 30, 30]);
  await expect(boxes(page)).toHaveCount(1);
  // Never off the picture.
  await drag(page, [50, 60], [99, 99]);
  near(await within(boxes(page).first(), sheet(page)), [70, 70, 30, 30]);
  await undo(page).click();
  await undo(page).click();
  near(await within(boxes(page).first(), sheet(page)), [40, 50, 20, 20]);
  await undo(page).click();
  await undo(page).click();
  await expect(boxes(page)).toHaveCount(0);
});

test("a_press_that_hardly_moves_makes_nothing", async ({ page }) => {
  await newPicture(page);
  await drag(page, [30, 30], [30.4, 30.4]);
  await drag(page, [30, 30], [60, 30.2]);
  await expect(boxes(page)).toHaveCount(0);
  await expect(undo(page)).toHaveAttribute("aria-disabled", "true");
});

test("drawn_zoomed_in_a_box_lands_where_it_was_drawn", async ({ page }) => {
  await newPicture(page);
  await top(page).getByRole("button", { name: "Zoom in" }).click();
  await still(page);
  await drag(page, [40, 40], [50, 50]);
  await top(page).getByRole("button", { name: "Whole picture" }).click();
  await still(page);
  near(await within(boxes(page).first(), sheet(page)), [40, 40, 10, 10]);
});

test("two_fingers_zoom_and_draw_nothing", async ({ page }) => {
  await newPicture(page);
  await pinch(top(page).locator("[data-picture]"), 80, 200, 0, 30);
  expect(await sheet(page).evaluate((el) => new DOMMatrix(getComputedStyle(el).transform).a)).toBeCloseTo(2.5, 1);
  await expect(boxes(page)).toHaveCount(0);
  await expect(undo(page)).toHaveAttribute("aria-disabled", "true");
});

test("boxes_are_joined_into_one_question_and_separated", async ({ page }) => {
  await newPicture(page);
  await drag(page, [10, 10], [20, 20]);
  await names(page).last().fill("Mitochondrion");
  await drag(page, [40, 40], [50, 50]);
  await drag(page, [70, 70], [80, 80]);
  await boxes(page).first().click();
  await top(page).getByRole("button", { name: "Join with another" }).click();
  await expect(top(page).locator("[data-picture-hint]")).toContainText("Choose the question to join to 1.");
  await boxes(page).nth(2).click();
  await expect(top(page).locator("[data-question]")).toHaveCount(2);
  await expect(top(page).locator("[data-question='1']")).toContainText("2 boxes");
  await top(page).getByRole("button", { name: "Separate its boxes" }).click();
  await expect(top(page).locator("[data-question]")).toHaveCount(3);
});

test("a_box_is_made_and_changed_by_the_keyboard", async ({ page }) => {
  await newPicture(page);
  await sheet(page).locator("img").waitFor();
  await top(page).locator("[data-put]").focus();
  await page.keyboard.press("Enter");
  await expect(boxes(page).first()).toBeFocused();
  near(await within(boxes(page).first(), sheet(page)), [40, 45, 20, 10]);
  await page.keyboard.press("ArrowLeft");
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("Shift+ArrowRight");
  await page.keyboard.press("Shift+ArrowDown");
  near(await within(boxes(page).first(), sheet(page)), [39, 44, 21, 11]);
  await page.keyboard.press("Delete");
  await expect(boxes(page)).toHaveCount(0);
  await expect(top(page).locator("[data-put]")).toBeFocused();
});

test("another_type_and_back_keeps_the_boxes", async ({ page }) => {
  await newPicture(page);
  await drag(page, [10, 10], [30, 30]);
  await top(page).getByLabel("Card type").selectOption("basic");
  await expect(top(page).locator("[data-field=front]")).not.toContainText("image-occlusion");
  await top(page).getByLabel("Card type").selectOption("picture");
  near(await within(boxes(page).first(), sheet(page)), [10, 10, 20, 20]);
});

const box = (n: number, left: number, name: string) => `{{c${String(n)}::image-occlusion:rect:left=${String(left)}:top=.4:width=.1:height=.1:name=${name}:oi=1}}`;
const STUDIED = `Which?\n\n![](media/${"0123456789abcdef".repeat(4)}.svg)\n\n${box(1, 0.1, "Nucleus")}\n${box(2, 0.4, "Vacuole")}`;

async function edit(page: Page, front: string, studied: string[]): Promise<void> {
  await open(page, front, studied);
  await top(page).locator("[data-card]").first().click();
  await top(page).getByRole("button", { name: "Edit", exact: true }).click();
  await settled(page);
}

test("removing_a_studied_question_asks_first", async ({ page }) => {
  await edit(page, STUDIED, ["c1"]);
  // Not studied: gone at once, and back by Undo.
  await top(page).getByRole("button", { name: "Remove question 2" }).click();
  await expect(boxes(page)).toHaveCount(1);
  await undo(page).click();
  await top(page).getByRole("button", { name: "Remove question 1" }).click();
  await expect(page.locator("[data-ask]")).toContainText("Remove Nucleus?");
  await page.locator("[data-ask]").getByRole("button", { name: "Cancel" }).click();
  await expect(boxes(page)).toHaveCount(2);
  await top(page).getByRole("button", { name: "Remove question 1" }).click();
  await page.locator("[data-ask]").getByRole("button", { name: "Remove" }).click();
  await expect(boxes(page)).toHaveCount(1);
  // A new one never takes its number, or the progress behind that.
  await drag(page, [70, 70], [80, 80]);
  await expect.poll(() => front(page)).toMatch(/\{\{c2::[^\n]+\n\{\{c3::/);
});

test("a_box_that_cannot_be_read_is_said_and_kept_until_taken_out", async ({ page }) => {
  await edit(page, `${STUDIED}\n{{c7::image-occlusion:star:left=.1}}`, []);
  await expect(top(page).locator("[data-broken-boxes]")).toContainText("A box can't be read, so it asks nothing:");
  await drag(page, [70, 70], [80, 80]);
  await expect.poll(() => front(page)).toMatch(/\{\{c8::[\s\S]*image-occlusion:star/);
  await top(page).getByRole("button", { name: "Take it out" }).click();
  await expect.poll(() => front(page)).not.toContain("star");
});

test("another_picture_goes_under_the_same_boxes", async ({ page }) => {
  await edit(page, STUDIED, ["c1"]);
  await pick(page, "Change picture");
  await expect.poll(() => front(page)).not.toContain("0123456789abcdef0123456789abcdef");
  expect(await front(page)).toContain(box(1, 0.1, "Nucleus"));
  await expect(boxes(page)).toHaveCount(2);
});

/** The page's next kept picture waits until `go` is called on the window. */
async function holdMedia(page: Page): Promise<void> {
  await page.evaluate(() => {
    const w = window as unknown as { kataFake: Fake; go: () => void };
    const keep = w.kataFake.addMedia.bind(w.kataFake);
    const held = new Promise<void>((resolve) => (w.go = resolve));
    w.kataFake.addMedia = async (bytes) => {
      await held;
      return keep(bytes);
    };
  });
}
const letGo = (page: Page) => page.evaluate(() => (window as unknown as { go: () => void }).go());
const note = (page: Page) => top(page).locator("[data-editor-note]");
const UNUSED = "That picture wasn't used, as the card changed while Kata was keeping it.";

test("typing_in_a_field_in_view_leaves_the_page_where_it_is", async ({ page }) => {
  test.skip(!test.info().project.name.startsWith("desktop"), "the phone's tools take room below the cursor");
  await newPicture(page);
  await top(page).locator("[data-field=front] .cm-content").click();
  const before = await sheet(page).boundingBox();
  await page.keyboard.type("Which part?");
  // Two frames: the field scrolls itself into view on the next.
  await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
  expect((await sheet(page).boundingBox())?.y).toBe(before?.y);
});

test("a_card_with_one_box_in_two_questions_opens", async ({ page }) => {
  await edit(page, STUDIED.replace("{{c1::", "{{c1,3::"), []);
  await expect(top(page).locator("[data-question]")).toHaveCount(3);
  await names(page).first().fill("Core");
  await expect.poll(() => front(page)).toContain("{{c1,3::image-occlusion:rect:left=.1:top=.4:width=.1:height=.1:name=Core");
});

test("escape_while_joining_only_stops_joining", async ({ page }) => {
  await newPicture(page);
  await drag(page, [10, 10], [20, 20]);
  await drag(page, [40, 40], [50, 50]);
  const hint = top(page).locator("[data-picture-hint]");
  const join = top(page).getByRole("button", { name: "Join with another" });
  await join.focus();
  await page.keyboard.press("Enter");
  // On to what can be joined, for a keyboard to choose with Enter.
  await expect(top(page).getByRole("button", { name: "Join question 1 to 2" })).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(hint).not.toContainText("Choose the question");
  await expect(boxes(page)).toHaveCount(2);
  await expect(join).toBeFocused();
  // Nor when a press elsewhere has left the focus nowhere.
  await join.click();
  await page.evaluate(() => (document.activeElement as HTMLElement).blur());
  await page.keyboard.press("Escape");
  await expect(hint).not.toContainText("Choose the question");
  await expect(boxes(page)).toHaveCount(2);
  await join.click();
  await top(page).getByRole("button", { name: "Join question 1 to 2" }).press("Enter");
  await expect(top(page).locator("[data-question]")).toHaveCount(1);
  await expect(top(page).locator("[data-question='1'] [data-number]")).toBeFocused();
  await top(page).getByRole("button", { name: "Separate its boxes" }).press("Enter");
  await expect(top(page).locator("[data-question]")).toHaveCount(2);
  await expect(top(page).locator("[data-question='1'] [data-number]")).toBeFocused();
});

test("another_type_for_a_studied_card_asks_first", async ({ page }) => {
  await edit(page, STUDIED, ["c1"]);
  const type = top(page).getByLabel("Card type");
  await type.selectOption("basic");
  await expect(page.locator("[data-ask]")).toContainText("Change this card's type?");
  await page.locator("[data-ask]").getByRole("button", { name: "Cancel" }).click();
  await expect(page.locator("[data-ask]")).toHaveCount(0);
  await expect(type).toHaveValue("picture");
  await expect(boxes(page)).toHaveCount(2);
  await type.selectOption("basic");
  await page.locator("[data-ask]").getByRole("button", { name: "Change type" }).click();
  await expect(type).toHaveValue("basic");
  await expect.poll(() => front(page)).not.toContain("image-occlusion");
  // Not yet lost: they come back while the editor is open.
  await type.selectOption("picture");
  await expect(boxes(page)).toHaveCount(2);
  await expect.poll(() => front(page)).toContain("{{c1::");
});

test("a_picture_kept_after_the_type_changed_leaves_the_card_alone", async ({ page }) => {
  await edit(page, STUDIED, []);
  await holdMedia(page);
  await pick(page, "Change picture");
  await top(page).getByLabel("Card type").selectOption("basic");
  await letGo(page);
  await expect(note(page)).toHaveText(UNUSED);
  await expect.poll(() => front(page)).toBe(`Which?\n\n![](media/${"0123456789abcdef".repeat(4)}.svg)`);
});

test("a_picture_kept_late_never_replaces_what_a_new_card_says", async ({ page }) => {
  await open(page);
  await top(page).getByRole("button", { name: "Add card", exact: true }).click();
  await still(page);
  await top(page).getByLabel("Card type").selectOption("picture");
  await holdMedia(page);
  await pick(page, "Choose a picture");
  await top(page).getByLabel("Card type").selectOption("basic");
  await top(page).locator("[data-field=front] .cm-content").fill("Capital of France?");
  await top(page).locator("[data-field=back] .cm-content").fill("Paris");
  await letGo(page);
  await expect(note(page)).toHaveText(UNUSED);
  await top(page).getByRole("button", { name: "Add card" }).click();
  await expect(note(page)).toHaveText("Added to Plant cells.");
  expect(await front(page)).toBe("Capital of France?");
});

/** The one card's front changed in another window, and its question `key` studied there. */
async function changeElsewhere(page: Page, front: string, key: string): Promise<void> {
  await page.evaluate(
    async ({ front, key }) => {
      const fake = (window as unknown as { kataFake: Fake }).kataFake;
      const { rows } = await fake.browse({ text: "", deck: null }, null, 10);
      const card = rows[0]?.id ?? "";
      await fake.editCard(card, (await fake.cardForEdit(card))?.seen ?? "", { front });
      await fake.review({ card, key }, "good", "flip", 1000);
    },
    { front, key },
  );
}

test("a_box_added_after_keeping_mine_takes_no_question_studied_elsewhere", async ({ page }) => {
  await edit(page, STUDIED, []);
  await changeElsewhere(page, `${STUDIED}\n${box(3, 0.7, "Wall")}`, "c3");
  await names(page).first().fill("Core");
  await top(page).locator("[data-changed-elsewhere]").getByRole("button", { name: "Keep mine" }).click();
  await expect.poll(() => front(page)).toContain("name=Core");
  await drag(page, [70, 70], [80, 80]);
  await expect.poll(() => front(page)).toMatch(/\{\{c1::[^\n]+\n\{\{c2::[^\n]+\n\{\{c4::[^\n]+$/);
});

test("undo_asks_before_it_takes_out_a_question_studied_elsewhere", async ({ page }) => {
  await edit(page, STUDIED, []);
  await drag(page, [70, 70], [80, 80]);
  await expect.poll(() => front(page)).toContain("{{c3::");
  await changeElsewhere(page, (await front(page)).replace("Which?", "Theirs?"), "c3");
  await names(page).first().fill("Core");
  await top(page).locator("[data-changed-elsewhere]").getByRole("button", { name: "Keep mine" }).click();
  await expect.poll(() => front(page)).toContain("name=Core");
  const asked = page.locator("[data-ask]");
  await undo(page).click();
  await expect(asked).toContainText("Remove question 3?");
  await asked.getByRole("button", { name: "Cancel" }).click();
  await expect(asked).toHaveCount(0);
  await expect(boxes(page)).toHaveCount(3);
  // The question closing puts the focus back a moment later, off the box.
  await expect(async () => {
    await boxes(page).first().focus();
    await page.keyboard.press("ControlOrMeta+z");
    await expect(asked).toBeVisible({ timeout: 500 });
  }).toPass();
  await asked.getByRole("button", { name: "Remove" }).click();
  await expect(boxes(page)).toHaveCount(2);
});

test("a_picture_kept_late_never_replaces_one_chosen_after_it", async ({ page }) => {
  await edit(page, STUDIED, []);
  const last = await page.evaluate(() => {
    const w = window as unknown as { kataFake: Fake; go: () => void };
    const held = new Promise<void>((resolve) => (w.go = resolve));
    let kept = 0;
    w.kataFake.addMedia = async () => {
      kept += 1;
      const name = `${String(kept).repeat(64)}.svg`;
      if (kept === 1) await held;
      return name;
    };
    return `${"2".repeat(64)}.svg`;
  });
  await pick(page, "Change picture");
  await pick(page, "Change picture");
  await expect.poll(() => front(page)).toContain(last);
  await letGo(page);
  await still(page);
  await names(page).first().fill("Core");
  await expect.poll(() => front(page)).toContain("name=Core");
  expect(await front(page)).toContain(last);
});

/** A new picture card with its picture and a box, whose adding waits until `go` is called on the window. */
async function newHeld(page: Page): Promise<void> {
  await open(page);
  await top(page).getByRole("button", { name: "Add card", exact: true }).click();
  await still(page);
  await top(page).getByLabel("Card type").selectOption("picture");
  await pick(page, "Choose a picture");
  await drag(page, [10, 10], [20, 20]);
  await page.evaluate(() => {
    const w = window as unknown as { kataFake: Fake; go: () => void };
    const add = w.kataFake.addCards.bind(w.kataFake);
    const held = new Promise<void>((resolve) => (w.go = resolve));
    w.kataFake.addCards = async (...args) => {
      await held;
      return add(...args);
    };
  });
}

test("a_box_drawn_while_a_card_is_added_starts_the_next", async ({ page }) => {
  await newHeld(page);
  await drag(page, [30, 30], [40, 40]);
  await top(page).getByRole("button", { name: "Add card" }).click();
  await top(page).getByRole("button", { name: "Remove question 1" }).click();
  await drag(page, [60, 60], [80, 80]);
  await letGo(page);
  await expect(note(page)).toHaveText("Added to Plant cells.");
  await expect(boxes(page)).toHaveCount(1);
  near((await within(boxes(page).first(), top(page).locator("[data-picture-sheet]"))).slice(0, 2), [60, 60], 1.5);
});

test("a_card_waits_for_the_box_being_drawn", async ({ page }) => {
  await newHeld(page);
  const at = await sheet(page).boundingBox();
  if (!at) throw new Error("no picture");
  const to = (x: number, y: number) => page.mouse.move(at.x + at.width * x, at.y + at.height * y, { steps: 3 });
  // Sent with the button still down: the box is in the card.
  await to(0.3, 0.3);
  await page.mouse.down();
  await to(0.4, 0.4);
  await boxes(page).first().focus();
  await page.keyboard.press("ControlOrMeta+Enter");
  await to(0.5, 0.5);
  await page.mouse.up();
  // Another begun before the card is in, and still being drawn when it is: the next card's, whole.
  await to(0.6, 0.6);
  await page.mouse.down();
  await to(0.63, 0.6);
  await letGo(page);
  await expect.poll(() => front(page)).toContain("image-occlusion");
  await to(0.8, 0.8);
  await page.mouse.up();
  await expect(note(page)).toHaveText("Added to Plant cells.");
  expect((await front(page)).match(/image-occlusion/g)).toHaveLength(2);
  await expect(boxes(page)).toHaveCount(1);
  near(await within(boxes(page).first(), sheet(page)), [60, 60, 20, 20], 1.5);
});

test("a_preview_follows_the_card_s_text_when_theirs_is_used", async ({ page }) => {
  await edit(page, STUDIED, []);
  await changeElsewhere(page, STUDIED.replace("Which?", "Theirs?"), "c1");
  await names(page).first().fill("Core");
  const asked = top(page).locator("[data-changed-elsewhere]");
  await expect(asked).toBeVisible();
  await top(page).getByRole("button", { name: "Preview" }).click();
  const shown = top(page).locator("[data-preview-front]");
  await expect(shown).toContainText("Which?");
  await asked.getByRole("button", { name: "Use theirs" }).click();
  await expect(shown).toContainText("Theirs?");
});

test("a_preview_follows_the_card_s_type", async ({ page }) => {
  await edit(page, STUDIED, []);
  await top(page).getByRole("button", { name: "Preview" }).click();
  const shown = top(page).locator("[data-preview-front]");
  await expect(shown.locator("[data-look]").first()).toBeVisible();
  await top(page).getByLabel("Card type").selectOption("basic");
  await expect(shown.locator("img")).toBeVisible();
  await expect(shown.locator("[data-look]")).toHaveCount(0);
});

test("a_picture_pasted_as_the_page_is_left_changes_nothing", async ({ page }) => {
  await edit(page, STUDIED, []);
  await page.evaluate(() => {
    document.querySelector("[data-page][data-top]")?.setAttribute("inert", "");
    const data = new DataTransfer();
    data.items.add(new File(["<svg xmlns='http://www.w3.org/2000/svg'/>"], "a.svg", { type: "image/svg+xml" }));
    const paste = new ClipboardEvent("paste", { bubbles: true, cancelable: true, clipboardData: data });
    document.body.dispatchEvent(paste);
    document.querySelector("[data-page][data-top]")?.removeAttribute("inert");
  });
  await still(page);
  await names(page).first().fill("Core");
  await expect.poll(() => front(page)).toContain("name=Core");
  expect(await front(page)).toContain("0123456789abcdef".repeat(4));
});

test("keeping_mine_after_the_type_changed_keeps_what_was_typed_since", async ({ page }) => {
  await edit(page, STUDIED, []);
  await changeElsewhere(page, `${STUDIED}\n${box(3, 0.7, "Wall")}`, "c3");
  await drag(page, [70, 70], [80, 80]);
  await expect(top(page).locator("[data-changed-elsewhere]")).toBeVisible();
  await top(page).getByLabel("Card type").selectOption("basic");
  await top(page).locator("[data-field=front] .cm-content").focus();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.type("Capital of France?");
  await top(page).locator("[data-changed-elsewhere]").getByRole("button", { name: "Keep mine" }).click();
  await expect.poll(async () => (await front(page)).trim()).toBe("Capital of France?");
});

test("a_picture_kept_late_never_goes_over_the_card_as_changed_elsewhere", async ({ page }) => {
  const theirs = STUDIED.replace("Which?", "Theirs?");
  await edit(page, STUDIED, []);
  await changeElsewhere(page, theirs, "c1");
  await names(page).first().fill("Core");
  const asked = top(page).locator("[data-changed-elsewhere]");
  await expect(asked).toBeVisible();
  await holdMedia(page);
  await pick(page, "Change picture");
  await asked.getByRole("button", { name: "Use theirs" }).click();
  await letGo(page);
  await expect(note(page)).toHaveText(UNUSED);
  await expect(top(page).locator("[data-field=front]")).toContainText("Theirs?");
  expect(await front(page)).toBe(theirs);
});

test("text_pasted_into_a_name_leaves_the_picture", async ({ page }) => {
  await edit(page, STUDIED, []);
  const name = names(page).first();
  await name.focus();
  const taken = await name.evaluate((el) => {
    const data = new DataTransfer();
    data.setData("text/plain", "Vacuole");
    data.items.add(new File([new Uint8Array([1])], "cell.png", { type: "image/png" }));
    const event = new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true });
    el.dispatchEvent(event);
    return event.defaultPrevented;
  });
  expect(taken).toBe(false);
  expect(await front(page)).toBe(STUDIED);
});

test("tabbing_to_a_box_out_of_sight_moves_the_picture_to_it", async ({ page }) => {
  await edit(page, `${STUDIED}\n${box(3, 0.88, "Wall")}`, []);
  await sheet(page).locator("img").waitFor();
  const frame = top(page).locator("[data-picture]");
  // In on the first box, so the last is far out of sight.
  await boxes(page).first().focus();
  await top(page).getByRole("button", { name: "Zoom in" }).filter({ visible: true }).click();
  await boxes(page).nth(1).focus();
  await page.keyboard.press("Tab");
  await expect(boxes(page).nth(2)).toBeFocused();
  await still(page);
  expect(await frame.evaluate((el) => [el.scrollLeft, el.scrollTop])).toEqual([0, 0]);
  const [left, , width] = await within(boxes(page).nth(2), frame);
  expect(left).toBeGreaterThanOrEqual(0);
  expect((left ?? 0) + (width ?? 0)).toBeLessThanOrEqual(100.5);
});

test("a_phone_s_tools_sit_at_the_bottom_and_give_way_to_the_keyboard", async ({ page }) => {
  test.skip(!test.info().project.name.startsWith("phone"), "phones only");
  await newPicture(page);
  await drag(page, [10, 10], [30, 30]);
  const tools = top(page).locator("[data-picture-tools]");
  const width = page.viewportSize()?.width ?? 0;
  const at = await tools.boundingBox();
  const tabs = await page.locator("[data-tabs]").boundingBox();
  expect(at?.width).toBe(width);
  expect((at?.y ?? 0) + (at?.height ?? 0)).toBeCloseTo(tabs?.y ?? 0, 0);
  // The page's end scrolls clear of them.
  await top(page).locator("summary").scrollIntoViewIfNeeded();
  await top(page).evaluate((el) => {
    for (let up: Element | null = el.querySelector("summary"); up; up = up.parentElement) up.scrollTop = up.scrollHeight;
  });
  const more = await top(page).locator("summary").boundingBox();
  expect((more?.y ?? 0) + (more?.height ?? 0)).toBeLessThanOrEqual(at?.y ?? 0);
  await names(page).first().click();
  await expect(tools).toBeHidden();
  await names(page).first().blur();
  await expect(tools).toBeVisible();
  await top(page).locator("[data-field=front] .cm-content").click();
  await expect(tools).toBeHidden();
  await expect(page.locator("[data-tool-row]")).toBeVisible();
});
