// SPDX-License-Identifier: AGPL-3.0-or-later
// Sync and backups: how sync stands in words, a device's clock set far
// ahead (decision 97), an offline device's late changes (decision 92),
// Rewind (decision 71) with a preview and an undo, export, and images no
// card uses.
import { expect, test, type Page } from "@playwright/test";
import type { SyncState, SyncStatus } from "../src/core/api";

const top = (page: Page) => page.locator("[data-page][data-top]");
const HOUR_MS = 3_600_000;
const DAY_MS = 24 * HOUR_MS;

interface Fake {
  createDeck(name: string, collection: null): Promise<string>;
  addCard(deck: string, kind: string, front: string, back: string): string;
  decks(day: { zone: string; now: number }): Promise<{ decks: { name: string; total: number }[] }>;
  setSync(state: SyncState, more?: Partial<SyncStatus>): void;
  choicesNotKept(on: boolean): void;
  syncListsFail(on: boolean): void;
  restoresFail(kind: "unreadable" | "failed" | null): void;
  opensFail(message: string | null, kind?: "notYet" | "failed"): void;
  changedElsewhere(): void;
  slowRewind(ms: number): void;
  setUnusedImages(count: number, bytes: number): void;
  holdUnused(): void;
  removalsFail(on: boolean): void;
  releaseUnused(): Promise<void>;
  cancelExport(cancel: boolean): void;
  exports(): number;
}

async function fake<T>(page: Page, f: string, ...args: unknown[]): Promise<T> {
  return page.evaluate(
    async ([name, rest]) => {
      const k = (window as unknown as { kataFake: Record<string, (...a: unknown[]) => unknown> }).kataFake;
      const fn = k[name as string];
      if (fn === undefined) throw new Error(`no ${String(name)}`);
      return (await fn.apply(k, rest as unknown[])) as T;
    },
    [f, args] as const,
  );
}

/** The app open on `library`, its made-up library ready. */
async function start(page: Page, library: string) {
  await page.goto(`/?library=${library}`);
  await expect(top(page)).toHaveAttribute("data-page", "home");
}

async function openSync(page: Page) {
  await page.locator("[data-place=you]").first().click();
  await expect(top(page)).toHaveAttribute("data-page", "you");
  await page.locator("[data-page-link=sync]").click();
  await expect(top(page)).toHaveAttribute("data-page", "sync");
}

async function cardsIn(page: Page): Promise<number> {
  return page.evaluate(async () => {
    const k = (window as unknown as { kataFake: Fake }).kataFake;
    const listed = await k.decks({ zone: "UTC", now: Date.now() });
    return listed.decks.reduce((sum, d) => sum + d.total, 0);
  });
}

const EVERY_STATE: readonly [SyncState, string][] = [
  [{ kind: "off" }, "Not syncing. This library is on this device only."],
  [{ kind: "starting" }, "Starting sync"],
  [{ kind: "waitingForIcloud" }, "Waiting for iCloud"],
  [{ kind: "syncing", applied: 3, claimed: 10 }, "Syncing: 3 of 10 changes"],
  [{ kind: "synced" }, "Synced just now"],
  [{ kind: "waiting" }, "Waiting for changes from your other devices to arrive"],
  [{ kind: "newerKata" }, "Kata on another device is newer. Update Kata to keep syncing."],
  [{ kind: "damaged", file: "changes/one.jsonl" }, "The sync folder's changes/one.jsonl can't be read"],
  [{ kind: "notDownloaded", file: "changes/one.jsonl" }, "hasn't downloaded to this device"],
  [{ kind: "folderGone" }, "The sync folder is missing, or looks new."],
  [{ kind: "diskFull" }, "This device is out of space, so sync is paused."],
  [{ kind: "failed" }, "Sync stopped for now and tries again shortly."],
];

test("sync_shows_its_state_in_words", async ({ page }) => {
  await start(page, "stacks");
  await openSync(page);
  const line = page.locator("[data-sync-line]");
  await expect(line).toHaveText("Not syncing. This library is on this device only.");
  await expect(page.getByRole("button", { name: "Choose a folder" })).toBeVisible();
  for (const [state, words] of EVERY_STATE) {
    await fake(page, "setSync", state, { lastOkMs: Date.now() });
    await expect(line).toContainText(words);
    await expect(page.locator("[data-sync]")).toHaveAttribute("data-state", state.kind);
  }
});

test("folder_trouble_shows_a_plain_line", async ({ page }) => {
  await start(page, "stacks");
  await openSync(page);
  await fake(page, "setSync", { kind: "folderGone" });
  await expect(page.locator("[data-sync-line]")).toContainText("The sync folder is missing");
  // The folder looks new: using it as it is, or choosing another.
  await expect(page.getByRole("button", { name: "Use this folder" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Change folder" })).toBeVisible();
  await page.getByRole("button", { name: "Use this folder" }).click();
  await expect(page.locator("[data-sync-line]")).toHaveText("Synced just now");
  await expect(page.getByRole("button", { name: "Use this folder" })).toHaveCount(0);
  for (const [state, words] of EVERY_STATE.filter(([s]) => ["newerKata", "diskFull", "notDownloaded"].includes(s.kind))) {
    await fake(page, "setSync", state);
    await expect(page.locator("[data-sync-line]")).toContainText(words);
    await expect(page.locator("[data-sync-line]")).toHaveAttribute("data-trouble", "");
  }
});

test("a_missing_folder_that_cant_be_used_says_what_to_check", async ({ page }) => {
  await start(page, "stacks");
  await openSync(page);
  await fake(page, "setSync", { kind: "folderGone" });
  await fake(page, "choicesNotKept", true);
  await page.getByRole("button", { name: "Use this folder" }).click();
  await expect(page.getByText("Kata couldn't use that folder. Check its drive or cloud folder is there, then try again.")).toBeVisible();
  await fake(page, "choicesNotKept", false);
  await page.getByRole("button", { name: "Use this folder" }).click();
  await expect(page.locator("[data-sync-line]")).toHaveText("Synced just now");
  await expect(page.getByText("Kata couldn't use that folder.")).toHaveCount(0);
});

test("choosing_a_folder_and_keeping_to_this_device", async ({ page }) => {
  await start(page, "stacks");
  await openSync(page);
  await page.getByRole("button", { name: "Choose a folder" }).click();
  await expect(page.locator("[data-sync-folder]")).toHaveText("Dropbox › Kata");
  await expect(page.locator("[data-sync-line]")).toHaveText("Synced just now");
  await page.getByRole("button", { name: "Keep on this device only" }).click();
  await expect(page.locator("[data-sync-line]")).toHaveText("Not syncing. This library is on this device only.");
  await expect(page.locator("[data-sync-folder]")).toHaveCount(0);
});

test("a_choice_that_cant_be_kept_says_so_and_sync_stays", async ({ page }) => {
  await start(page, "stacks");
  await openSync(page);
  await page.getByRole("button", { name: "Choose a folder" }).click();
  await expect(page.locator("[data-sync-folder]")).toHaveText("Dropbox › Kata");
  await fake(page, "choicesNotKept", true);
  await page.getByRole("button", { name: "Keep on this device only" }).click();
  await expect(page.locator("[data-sync-not-kept]")).toHaveText("Kata couldn't keep that choice, so sync is as it was. Try again.");
  await expect(page.locator("[data-sync-folder]")).toHaveText("Dropbox › Kata");
  // Still said after the next reads, until the next try.
  await page.waitForTimeout(2_500);
  await expect(page.locator("[data-sync-not-kept]")).toHaveCount(1);
  await fake(page, "choicesNotKept", false);
  await page.getByRole("button", { name: "Keep on this device only" }).click();
  await expect(page.locator("[data-sync-not-kept]")).toHaveCount(0);
  await expect(page.locator("[data-sync-folder]")).toHaveCount(0);
});

test("a_device_clock_ahead_is_named_with_how_far", async ({ page }) => {
  await start(page, "stacks");
  await openSync(page);
  await expect(page.locator("[data-clock-ahead]")).toHaveCount(0);
  await fake(page, "setSync", { kind: "synced" }, { clockAhead: { device: "the study Mac", aheadMs: 366 * DAY_MS } });
  await expect(page.locator("[data-clock-ahead]")).toHaveText(
    "Kata on the study Mac has its clock about 1 year ahead. Set its clock right; Rewind can undo what it did meanwhile.",
  );
  await fake(page, "setSync", { kind: "synced" }, { clockAhead: { device: "another device", aheadMs: 3 * DAY_MS + HOUR_MS } });
  await expect(page.locator("[data-clock-ahead]")).toContainText("Kata on another device has its clock about 3 days ahead.");
});

test("the_offline_device_note_shows_after_a_late_sync", async ({ page }) => {
  await start(page, "stacks");
  await openSync(page);
  await expect(page.locator("[data-offline-note]")).toHaveCount(0);
  await fake(page, "setSync", { kind: "synced" }, { offlineNote: true });
  await expect(page.locator("[data-offline-note]")).toHaveText(
    "Changes made on another device before your last rewind have just synced, on top of it. Rewind again if you need to.",
  );
});

// Points are the ends of clock hours; in a zone a whole number of hours
// from UTC they end on the hour.
test.describe(() => {
  test.use({ timezoneId: "Europe/London" });

  test("rewind_previews_then_rewinds_and_can_be_undone", async ({ page }) => {
    await page.clock.install({ time: new Date("2026-12-14T09:10:00Z") });
    await start(page, "empty");
    const deck = await fake<string>(page, "createDeck", "Words", null);
    await page.clock.fastForward("01:20:00");
    await fake(page, "addCard", deck, "basic", "one", "un");
    await fake(page, "addCard", deck, "basic", "two", "deux");
    await page.clock.fastForward("01:00:00");
    await fake(page, "addCard", deck, "basic", "three", "trois");
    await page.clock.fastForward("01:00:00");
    expect(await cardsIn(page)).toBe(3);
    await openSync(page);
    // The points: the ends of 9 to 10 and 10 to 11 today (11 to 12 is where the library is now).
    const points = page.locator("[data-rewind-point]");
    await expect(points).toHaveText(["11:00", "10:00"]);
    await expect(page.locator("[data-rewind-day]")).toHaveText(["Today"]);
    await points.filter({ hasText: "10:00" }).click();
    await expect(points.filter({ hasText: "10:00" })).toHaveAttribute("aria-pressed", "true");
    await expect(page.locator("[data-rewind-preview]")).toContainText("Removes 3 cards, decks or collections made since.");
    await page.getByRole("button", { name: "Rewind to here" }).click();
    await expect(page.locator("[data-rewind-result]")).toHaveText("Rewound to 10:00 today.");
    expect(await cardsIn(page)).toBe(0);
    const done = page.locator("[data-rewind-done]");
    await expect(done).toHaveCount(1);
    await expect(done).toContainText("Rewound at 12:30 today.");
    await done.getByRole("button", { name: "Undo this rewind" }).click();
    await expect(page.locator("[data-rewind-result]")).toHaveText("The rewind is undone.");
    expect(await cardsIn(page)).toBe(3);
  });

  test("a_rewind_brings_back_a_draft_deleted_with_its_deck", async ({ page }) => {
    await page.clock.install({ time: new Date("2026-12-14T09:10:00Z") });
    await start(page, "empty");
    const deck = await fake<string>(page, "createDeck", "Words", null);
    await fake(page, "addDraftCard", deck, "basic", "one", "un", { by: "Test Assistant", source: null, passage: null });
    await page.clock.fastForward("01:00:00");
    await fake(page, "deleteDeck", deck);
    expect((await fake<{ drafts: number }>(page, "draftCounts")).drafts).toBe(0);
    await page.clock.fastForward("01:00:00");
    // The oldest point: before the delete.
    const point = (await fake<{ key: string }[]>(page, "rewindPoints")).at(-1);
    await fake(page, "rewind", point?.key);
    expect((await fake<{ drafts: number }>(page, "draftCounts")).drafts).toBe(1);
  });

  test("an_edit_read_before_a_rewind_that_changed_the_card_asks_first", async ({ page }) => {
    await page.clock.install({ time: new Date("2026-12-14T09:10:00Z") });
    await start(page, "empty");
    const deck = await fake<string>(page, "createDeck", "Words", null);
    const id = await fake<string>(page, "addCard", deck, "basic", "France", "Paris");
    await page.clock.fastForward("01:00:00");
    const read = await fake<{ seen: string }>(page, "cardForEdit", id);
    await fake(page, "editCard", id, read.seen, { back: "Paris, later" });
    await page.clock.fastForward("01:00:00");
    // The oldest point: before the edit.
    const point = (await fake<{ key: string }[]>(page, "rewindPoints")).at(-1);
    await fake(page, "rewind", point?.key);
    expect(await fake<{ back: string }>(page, "cardForEdit", id)).toMatchObject({ back: "Paris" });
    // Read when the card said "Paris", as it says again: the rewind still changed it since.
    expect(await fake<{ kind: string }>(page, "editCard", id, read.seen, { back: "Paris (mine)" })).toMatchObject({ kind: "changedElsewhere" });
  });

  test("a_rewind_shows_its_progress", async ({ page }) => {
    await page.clock.install({ time: new Date("2026-12-14T09:10:00Z") });
    await start(page, "empty");
    const deck = await fake<string>(page, "createDeck", "Words", null);
    await page.clock.fastForward("01:00:00");
    await fake(page, "addCard", deck, "basic", "one", "un");
    await page.clock.fastForward("01:00:00");
    await fake(page, "slowRewind", 4_000);
    await openSync(page);
    await page.locator("[data-rewind-point]").first().click();
    await page.getByRole("button", { name: "Rewind to here" }).click();
    await page.clock.runFor(1_500);
    await expect(page.locator("[data-rewind-progress]")).toBeVisible();
    await expect(page.getByRole("button", { name: "Rewind to here" })).toBeDisabled();
    await page.clock.runFor(4_000);
    await expect(page.locator("[data-rewind-result]")).toHaveText("Rewound to 10:00 today.");
    await expect(page.locator("[data-rewind-progress]")).toHaveCount(0);
  });
});

test("nothing_to_rewind_says_so", async ({ page }) => {
  await start(page, "empty");
  await openSync(page);
  const none = page.locator("[data-rewind-none]");
  await expect(none).toHaveText("Nothing to rewind yet. Each hour you make changes in becomes a point to go back to.");
  // Home's step inside a "nothing here" box (decision 172).
  const [pad, root] = await none.evaluate((el) => [getComputedStyle(el).paddingTop, getComputedStyle(document.documentElement).fontSize]);
  expect(pad).toBe(root);
});

test("export_saves_a_file", async ({ page }) => {
  await start(page, "stacks");
  await openSync(page);
  await page.getByRole("button", { name: "Export" }).click();
  await expect(page.locator("[data-export-result]")).toHaveText("Saved as Kata export.jsonl.");
  expect(await fake<number>(page, "exports")).toBe(1);
  await fake(page, "cancelExport", true);
  await page.getByRole("button", { name: "Export" }).click();
  await expect(page.locator("[data-export-result]")).toHaveCount(0);
  expect(await fake<number>(page, "exports")).toBe(1);
});

// An image added in the last day isn't counted yet (decision 156), so
// "none" says so rather than claiming every image is on a card.
test("no_unused_images_says_new_ones_wait_a_day", async ({ page }) => {
  await start(page, "stacks");
  await openSync(page);
  await expect(page.locator("[data-unused]")).toHaveText("Every image is used by a card, or was added in the last day.");
  await expect(page.getByRole("button", { name: "Remove" })).toHaveCount(0);
});

test("unused_images_show_their_size_and_remove", async ({ page }) => {
  await start(page, "stacks");
  await fake(page, "setUnusedImages", 3, 2_500_000);
  await openSync(page);
  await expect(page.locator("[data-unused]")).toHaveText("3 images no card uses, 2.5 MB.");
  await page.getByRole("button", { name: "Remove" }).click();
  await expect(page.locator("[data-unused]")).toHaveText("Removed 2.5 MB. Every image left is used by a card, or was added in the last day.");
  await expect(page.getByRole("button", { name: "Remove" })).toHaveCount(0);
});

test("an_older_count_never_shows_over_a_removal", async ({ page }) => {
  await start(page, "stacks");
  await fake(page, "setUnusedImages", 3, 2_500_000);
  await openSync(page);
  await expect(page.locator("[data-unused]")).toHaveText("3 images no card uses, 2.5 MB.");
  // A change elsewhere counts again, and that count answers late.
  await fake(page, "holdUnused");
  await fake(page, "changedElsewhere");
  await page.getByRole("button", { name: "Remove" }).click();
  await expect(page.locator("[data-unused]")).toHaveText("Removed 2.5 MB. Every image left is used by a card, or was added in the last day.");
  await fake(page, "releaseUnused");
  await expect(page.locator("[data-unused]")).toHaveText("Removed 2.5 MB. Every image left is used by a card, or was added in the last day.");
  await expect(page.getByRole("button", { name: "Remove" })).toHaveCount(0);
});

test("a_removal_that_fails_still_shows_the_latest_count", async ({ page }) => {
  await start(page, "stacks");
  await fake(page, "setUnusedImages", 3, 2_500_000);
  await openSync(page);
  await expect(page.locator("[data-unused]")).toHaveText("3 images no card uses, 2.5 MB.");
  // A change elsewhere counts again, late; the removal meanwhile fails.
  await fake(page, "setUnusedImages", 5, 4_000_000);
  await fake(page, "holdUnused");
  await fake(page, "changedElsewhere");
  await fake(page, "removalsFail", true);
  await page.getByRole("button", { name: "Remove" }).click();
  await expect(page.getByText("Kata couldn't remove them. Try again.")).toBeVisible();
  await fake(page, "releaseUnused");
  await expect(page.locator("[data-unused]")).toHaveText("5 images no card uses, 4 MB.");
});

const BACKUPS = [
  { id: "2026-12-14.jsonl.gz", day: "2026-12-14", size: 1_200_000, partial: false },
  { id: "2026-12-13 partial.jsonl.gz", day: "2026-12-13", size: 900_000, partial: true },
];

test("a_list_that_reads_again_clears_its_problem", async ({ page }) => {
  await start(page, "stacks");
  await fake(page, "syncListsFail", true);
  await openSync(page);
  await expect(page.getByText("Kata couldn't list the backups.")).toBeVisible();
  await expect(page.getByText("Kata couldn't list the libraries on this device.")).toBeVisible();
  await expect(page.getByText("Kata couldn't count the images no card uses.")).toBeVisible();
  await expect(page.getByText("Kata couldn't read the points to rewind to. Try again soon.")).toBeVisible();
  await fake(page, "syncListsFail", false);
  await fake(page, "changedElsewhere");
  await expect(page.getByText("Kata couldn't list the backups.")).toHaveCount(0);
  await expect(page.getByText("Kata couldn't list the libraries on this device.")).toHaveCount(0);
  await expect(page.getByText("Kata couldn't count the images no card uses.")).toHaveCount(0);
  await expect(page.getByText("Kata couldn't read the points to rewind to. Try again soon.")).toHaveCount(0);
});

test("removing_images_says_only_what_failed", async ({ page }) => {
  await start(page, "stacks");
  await fake(page, "setUnusedImages", 3, 2_500_000);
  await openSync(page);
  await expect(page.locator("[data-unused]")).toContainText("3 images");
  // Removed, but the count after can't be read.
  await fake(page, "syncListsFail", true);
  await page.getByRole("button", { name: "Remove" }).click();
  await expect(page.getByText("Kata couldn't count the images no card uses.")).toBeVisible();
  await expect(page.getByText("Kata couldn't remove them. Try again.")).toHaveCount(0);
  await expect(page.locator("[data-unused]")).toHaveText("Removed 2.5 MB. Every image left is used by a card, or was added in the last day.");
  // Two more unused, counted; then a count that fails leaves them shown.
  await fake(page, "syncListsFail", false);
  await fake(page, "setUnusedImages", 2, 1_000_000);
  await fake(page, "changedElsewhere");
  await expect(page.locator("[data-unused]")).toContainText("2 images");
  await fake(page, "syncListsFail", true);
  await fake(page, "changedElsewhere");
  await expect(page.getByText("Kata couldn't count the images no card uses.")).toBeVisible();
  // The removal's own count, read again, clears the line.
  await fake(page, "syncListsFail", false);
  await page.getByRole("button", { name: "Remove" }).click();
  await expect(page.locator("[data-unused]")).toContainText("Removed 1 MB");
  await expect(page.getByText("Kata couldn't count the images no card uses.")).toHaveCount(0);
});

test("a_restore_that_fails_says_why", async ({ page }) => {
  await start(page, "stacks");
  await fake(page, "setBackups", BACKUPS);
  await openSync(page);
  const first = page.locator("[data-backup]").first();
  await fake(page, "restoresFail", "unreadable");
  await first.getByRole("button", { name: "Restore to a new library" }).click();
  await expect(first.getByRole("alert")).toHaveText("Kata couldn't restore this backup. It may still be downloading; try again soon.");
  await fake(page, "restoresFail", "failed");
  await first.getByRole("button", { name: "Restore to a new library" }).click();
  await expect(first.getByRole("alert")).toHaveText("Kata couldn't restore this backup. Try again.");
});

test("changing_the_folder_lists_that_folder_s_backups", async ({ page }) => {
  await start(page, "stacks");
  await fake(page, "setBackups", BACKUPS);
  await openSync(page);
  await expect(page.locator("[data-backup]")).toHaveCount(2);
  // The folder changed to holds one of its own, and gets today's with its first round.
  const [own] = BACKUPS;
  await fake(page, "setBackups", [{ ...own, id: "other 1" }]);
  await page.getByRole("button", { name: "Choose a folder" }).click();
  await expect(page.locator("[data-backup]")).toHaveCount(1);
  await fake(page, "setSync", { kind: "starting" } satisfies SyncState, { lastOkMs: null });
  await expect(page.locator("[data-sync-line]")).toHaveText("Starting sync");
  await fake(page, "setBackups", [{ ...own, id: "other 2" }, { ...own, id: "other 1" }]);
  await fake(page, "setSync", { kind: "synced" } satisfies SyncState, { lastOkMs: Date.now() });
  await expect(page.locator("[data-backup]")).toHaveCount(2);
  await expect(page.getByText("Backups stay in the folder they were made in")).toBeVisible();
});

test("a_folder_that_cant_be_listed_never_shows_the_last_one_s_backups", async ({ page }) => {
  await start(page, "stacks");
  await fake(page, "setBackups", BACKUPS);
  await openSync(page);
  await expect(page.locator("[data-backup]")).toHaveCount(2);
  await fake(page, "syncListsFail", true);
  await page.getByRole("button", { name: "Choose a folder" }).click();
  await expect(page.getByText("Kata couldn't list the backups.")).toBeVisible();
  await expect(page.locator("[data-backup]")).toHaveCount(0);
});

test("a_backup_from_another_folder_is_never_restored_in_its_place", async ({ page }) => {
  await start(page, "stacks");
  await fake(page, "setBackups", BACKUPS);
  await openSync(page);
  const rows = page.locator("[data-backup]");
  await expect(rows).toHaveCount(2);
  const [own] = BACKUPS;
  await fake(page, "setBackups", [{ ...own, id: "other 1" }]);
  await rows.first().getByRole("button", { name: "Restore to a new library" }).click();
  await expect(page.getByRole("alert")).toHaveText("The backups have changed, so nothing was restored. Here they are now: choose again.");
  await expect(rows).toHaveCount(1);
  await rows.first().getByRole("button", { name: "Restore to a new library" }).click();
  await expect(page.locator("[data-restore-result]")).toContainText("Restored as Backup of 14 Dec 2026");
  await expect(page.getByRole("alert")).toHaveCount(0);
});

test("backups_list_by_day_with_their_size", async ({ page }) => {
  await start(page, "stacks");
  await fake(page, "setBackups", BACKUPS);
  await openSync(page);
  const rows = page.locator("[data-backup]");
  await expect(rows).toHaveCount(2);
  await expect(rows.nth(0)).toContainText("14 Dec 2026");
  await expect(rows.nth(0)).toContainText("1.2 MB");
  await expect(rows.nth(1)).toContainText("Partial: made by a device missing some changes.");
});

test("no_backups_says_when_they_come", async ({ page }) => {
  await start(page, "stacks");
  await openSync(page);
  await expect(page.locator("[data-backups-none]")).toHaveText("No backups yet. Kata makes one each day.");
});

test("a_restored_backup_opens_in_its_own_folder_with_sync_off", async ({ page }) => {
  await start(page, "stacks");
  await fake(page, "setBackups", BACKUPS);
  await openSync(page);
  await page.locator("[data-backup]").first().getByRole("button", { name: "Restore to a new library" }).click();
  await expect(page.locator("[data-restore-result]")).toHaveText(
    "Restored as Backup of 14 Dec 2026: a library of its own on this device, with sync off. Your library is as it was.",
  );
  const libraries = page.locator("[data-library]");
  await expect(libraries).toHaveText([/Your library/, /Backup of 14 Dec 2026/]);
  await expect(libraries.first()).toHaveAttribute("data-open", "");
  await libraries.nth(1).getByRole("button", { name: "Open" }).click();
  await expect(top(page)).toHaveAttribute("data-page", "home");
  await openSync(page);
  await expect(page.locator("[data-library][data-open]")).toContainText("Backup of 14 Dec 2026");
  await expect(page.locator("[data-sync-line]")).toHaveText("Not syncing. This library is on this device only.");
  await page.locator("[data-library]").first().getByRole("button", { name: "Open" }).click();
  await expect(top(page)).toHaveAttribute("data-page", "home");
  await openSync(page);
  await expect(page.locator("[data-library][data-open]")).toContainText("Your library");
});

test("two_restores_on_one_day_both_keep", async ({ page }) => {
  await start(page, "stacks");
  await fake(page, "setBackups", BACKUPS);
  await openSync(page);
  const restore = page.locator("[data-backup]").first().getByRole("button", { name: "Restore to a new library" });
  await restore.click();
  await expect(page.locator("[data-restore-result]")).toContainText("Backup of 14 Dec 2026:");
  await restore.click();
  await expect(page.locator("[data-restore-result]")).toContainText("Backup of 14 Dec 2026 (2):");
  await expect(page.locator("[data-library] p")).toHaveText(["Your library", "Backup of 14 Dec 2026", "Backup of 14 Dec 2026 (2)"]);
});

test("your_library_can_be_opened_when_the_list_has_lost_the_one_open", async ({ page }) => {
  // A restored library is open, but the list of libraries couldn't be read,
  // so it names only the main library, which isn't the one open.
  await page.addInitScript(() => {
    sessionStorage.setItem("kata-fake-libraries", JSON.stringify({ open: "lost", restored: [] }));
  });
  await start(page, "stacks");
  await openSync(page);
  const libraries = page.locator("[data-library]");
  await expect(libraries).toHaveText([/Your library/]);
  await expect(libraries.first().getByRole("button", { name: "Open" })).toBeVisible();
});

test("a_library_that_cant_open_yet_says_why", async ({ page }) => {
  await start(page, "stacks");
  await fake(page, "setBackups", BACKUPS);
  await openSync(page);
  await page.locator("[data-backup]").first().getByRole("button", { name: "Restore to a new library" }).click();
  await fake(page, "opensFail", "a kata command is still working on that library; open it once it has finished");
  await page.locator("[data-library]").nth(1).getByRole("button", { name: "Open" }).click();
  await expect(page.getByRole("alert")).toHaveText(
    "A kata command is still working on that library; open it once it has finished. The library open now stays open.",
  );
});

test("a_library_that_fails_to_open_keeps_the_pages_own_words", async ({ page }) => {
  await start(page, "stacks");
  await fake(page, "setBackups", BACKUPS);
  await openSync(page);
  await page.locator("[data-backup]").first().getByRole("button", { name: "Restore to a new library" }).click();
  await fake(page, "opensFail", "opening the library stopped part way: task 7 panicked", "failed");
  await page.locator("[data-library]").nth(1).getByRole("button", { name: "Open" }).click();
  await expect(page.getByRole("alert")).toHaveText("Kata couldn't open Backup of 14 Dec 2026. The library open now stays open.");
});
