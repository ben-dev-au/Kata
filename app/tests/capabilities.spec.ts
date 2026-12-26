// SPDX-License-Identifier: AGPL-3.0-or-later
// A build that lacks something leaves it out (decision 146): the web demo
// has no sync folder, no files and no local server. `?build=demo` gives the
// made-up core the demo's capabilities.
import { expect, test, type Locator, type Page } from "@playwright/test";

const top = (page: Page): Locator => page.locator("[data-page][data-top]");

async function offered(page: Page, address: string): Promise<{ sync: number; connections: number; importPage: number; importMenu: number; image: number }> {
  await page.goto(address);
  await page.locator("[data-page=home] [data-deck]").first().waitFor();
  await page.locator("[data-page=home]").getByRole("button", { name: "New", exact: true }).click();
  const importMenu = await page.getByRole("menuitem", { name: "Import…" }).count();
  await page.keyboard.press("Escape");
  await page.locator("[data-page=home] [data-deck]").first().click();
  await top(page).getByRole("button", { name: "Add card", exact: true }).click();
  await expect(top(page)).toHaveAttribute("data-page", "editor");
  // A phone shows its tool row (Image among them) only while a field has focus.
  await top(page).locator("[data-field=front] .cm-content").click();
  await expect(page.getByRole("button", { name: "Bold" }).first()).toBeVisible();
  const image = await page.getByRole("button", { name: "Image" }).count();
  await page.goto(address);
  await page.locator("[data-place=settings]").first().click();
  await expect(page.locator("[data-page=settings]")).toBeVisible();
  return {
    sync: await page.locator("[data-page-link=sync]").count(),
    connections: await page.locator("[data-page-link=connections]").count(),
    importPage: await page.locator("[data-page-link=import]").count(),
    importMenu,
    image,
  };
}

test("every_build_but_the_demo_offers_everything", async ({ page }) => {
  const seen = await offered(page, "/");
  expect(seen.sync).toBeGreaterThan(0);
  expect(seen.connections).toBeGreaterThan(0);
  expect(seen.importPage).toBeGreaterThan(0);
  expect(seen.importMenu).toBe(1);
  expect(seen.image).toBeGreaterThan(0);
});

test("the_demo_offers_no_sync_files_import_or_connections", async ({ page }) => {
  expect(await offered(page, "/?build=demo")).toEqual({ sync: 0, connections: 0, importPage: 0, importMenu: 0, image: 0 });
});

test("the_demo_asks_no_folder_on_first_launch", async ({ page }) => {
  await page.goto("/?library=new&build=demo");
  await expect(page.locator("[data-page=home]")).toBeVisible();
  await expect(page.locator("[data-first-launch]")).toHaveCount(0);
});

/** Drops a small PNG on the editor's Front field; how many times its bytes were read to keep it. */
async function dropImage(page: Page, address: string): Promise<number> {
  await page.goto(address);
  await page.locator("[data-page=home] [data-deck]").first().click();
  await top(page).getByRole("button", { name: "Add card", exact: true }).click();
  const front = top(page).locator("[data-field=front] .cm-content");
  await front.click();
  return front.evaluate((field) => {
    const png = Uint8Array.from(atob("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII="), (c) => c.charCodeAt(0));
    const carried = new DataTransfer();
    carried.items.add(new File([png], "dot.png", { type: "image/png" }));
    // Keeping an image starts by reading its bytes, inside the drop itself:
    // count those reads, so the answer needs no waiting.
    const read = Blob.prototype.arrayBuffer;
    let reads = 0;
    Blob.prototype.arrayBuffer = function (this: Blob) {
      reads += 1;
      return read.call(this);
    };
    try {
      field.dispatchEvent(new DragEvent("drop", { dataTransfer: carried, bubbles: true, cancelable: true }));
    } finally {
      Blob.prototype.arrayBuffer = read;
    }
    return reads;
  });
}

test("every_build_but_the_demo_keeps_a_dropped_image", async ({ page }) => {
  expect(await dropImage(page, "/")).toBe(1);
  await expect(top(page).locator("[data-field=front] .cm-content")).toContainText("![");
});

test("the_demo_keeps_no_dropped_image", async ({ page }) => {
  expect(await dropImage(page, "/?build=demo")).toBe(0);
  await expect(page.getByText(/can.t keep/i)).toHaveCount(0);
});

/** Drops a small PNG on Many cards' first Front cell; how many times its bytes were read to keep it. */
async function dropImageInMany(page: Page, address: string): Promise<number> {
  await page.goto(address);
  await page.locator("[data-page=home] [data-deck]").first().click();
  await top(page).getByRole("button", { name: "Add card", exact: true }).click();
  await expect(top(page)).toHaveAttribute("data-page", "editor");
  await top(page).getByRole("button", { name: "Many cards" }).click();
  const first = top(page).locator("[data-row='0'] [data-cell='front']");
  await first.click();
  return top(page)
    .locator("[data-cell] .cm-content")
    .evaluate((field) => {
    const png = Uint8Array.from(atob("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII="), (c) => c.charCodeAt(0));
    const carried = new DataTransfer();
    carried.items.add(new File([png], "dot.png", { type: "image/png" }));
    // Keeping an image starts by reading its bytes, inside the drop itself:
    // count those reads, so the answer needs no waiting.
    const read = Blob.prototype.arrayBuffer;
    let reads = 0;
    Blob.prototype.arrayBuffer = function (this: Blob) {
      reads += 1;
      return read.call(this);
    };
    try {
      field.dispatchEvent(new DragEvent("drop", { dataTransfer: carried, bubbles: true, cancelable: true }));
    } finally {
      Blob.prototype.arrayBuffer = read;
    }
    return reads;
  });
}

test("every_build_but_the_demo_keeps_an_image_dropped_in_many_cards", async ({ page }) => {
  expect(await dropImageInMany(page, "/")).toBe(1);
  await expect(top(page).locator("[data-cell] .cm-content")).toContainText("![");
});

test("the_demo_keeps_no_image_dropped_in_many_cards", async ({ page }) => {
  expect(await dropImageInMany(page, "/?build=demo")).toBe(0);
  await expect(top(page).locator("[data-many-note]")).toHaveText("");
});
