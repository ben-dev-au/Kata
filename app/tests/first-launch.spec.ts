// SPDX-License-Identifier: AGPL-3.0-or-later
// First launch (decision 70): one screen asks where the cards live, iCloud
// Drive, another folder or this device only, then Home, empty, with New
// deck and Import. No sample deck and no tour. A device joining a folder
// sees its cards come in on Home.
import { expect, test, type Page } from "@playwright/test";
import type { SyncState, SyncStatus } from "../src/core/api";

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

/** Reads of the decks wait until `letDecksGo`, as with many cards. */
async function holdDecks(page: Page): Promise<void> {
  await page.evaluate(() => {
    const w = window as unknown as { kataFake: { decks: (day: unknown) => Promise<unknown> }; letGo: () => void };
    const read = w.kataFake.decks.bind(w.kataFake);
    const held = new Promise<void>((done) => (w.letGo = done));
    w.kataFake.decks = (day) => held.then(() => read(day));
  });
}

/** Until Home has asked how sync stands and taken in the answer: whatever was set before this, it has seen. */
async function homeLooks(page: Page): Promise<void> {
  await page.evaluate(async () => {
    const k = (window as unknown as { kataFake: { syncStatus: () => Promise<unknown> } }).kataFake;
    const ask = k.syncStatus.bind(k);
    await new Promise<void>((done) => {
      k.syncStatus = async () => {
        k.syncStatus = ask;
        const found = await ask();
        // After those waiting for this answer have had it.
        setTimeout(done);
        return found;
      };
    });
  });
}

const letDecksGo = (page: Page) => page.evaluate(() => (window as unknown as { letGo: () => void }).letGo());

const first = (page: Page) => page.locator("[data-first-launch]");
const home = (page: Page) => page.locator("[data-page=home]");

test("first_launch_offers_icloud_another_folder_or_this_device", async ({ page }) => {
  await page.goto("/?library=new");
  await expect(first(page).getByRole("heading", { level: 1 })).toHaveText("Where should Kata keep your cards?");
  await expect(first(page).locator("[data-choice]")).toHaveCount(3);
  await expect(first(page).locator("[data-choice=icloud]")).toContainText("iCloud Drive");
  await expect(first(page).locator("[data-choice=icloud]")).toContainText("Recommended on Apple devices");
  await expect(first(page).locator("[data-choice=folder]")).toContainText("Another folder");
  await expect(first(page).locator("[data-choice=device]")).toContainText("Only on this device for now");
  await expect(first(page).locator("[data-choice=device]")).toContainText("turn on sync later, in Settings under Sync and backups");
  // Nobody needs to make the folder first.
  await expect(first(page).locator("[data-choice=icloud]")).toContainText("Kata makes its own folder there");
  await expect(first(page).locator("[data-choice=folder]")).toContainText("Kata makes its own folder there");
  await expect(home(page)).toHaveCount(0);
  await first(page).locator("[data-choice=icloud]").click();
  await expect(home(page)).toBeVisible();
  expect((await fake<SyncStatus>(page, "syncStatus")).folder).toBe("iCloud Drive › Kata");
});

test("choosing_this_device_goes_to_an_empty_home_with_new_deck_and_import", async ({ page }) => {
  await page.goto("/?library=new");
  await first(page).locator("[data-choice=device]").click();
  await expect(home(page)).toBeVisible();
  await expect(first(page)).toHaveCount(0);
  await expect(home(page).locator("[data-ready]")).toContainText("No decks yet. Add one to start.");
  await expect(home(page).locator("[data-deck]")).toHaveCount(0);
  await home(page).getByRole("button", { name: "New", exact: true }).click();
  await expect(page.getByRole("menuitem", { name: "New deck" })).toBeVisible();
  await expect(page.getByRole("menuitem", { name: "Import…" })).toBeVisible();
  expect((await fake<SyncStatus>(page, "syncStatus")).state.kind).toBe("off");
});

test("a_cancelled_picker_returns_to_the_choice", async ({ page }) => {
  await page.goto("/?library=new");
  await expect(first(page)).toBeVisible();
  await fake(page, "cancelPicker", true);
  const folder = first(page).locator("[data-choice=folder]");
  await folder.click();
  await expect(folder).toBeFocused();
  await expect(home(page)).toHaveCount(0);
  await expect(first(page).locator("[data-choice]")).toHaveCount(3);
  await fake(page, "cancelPicker", false);
  await folder.click();
  await expect(home(page)).toBeVisible();
  expect((await fake<SyncStatus>(page, "syncStatus")).folder).toBe("Dropbox › Kata");
});

test("a_cancelled_icloud_picker_returns_to_the_choice", async ({ page }) => {
  // The iPhone chooses iCloud Drive in Files' picker, which can be closed.
  await page.goto("/?library=new");
  await expect(first(page)).toBeVisible();
  await fake(page, "cancelPicker", true);
  const icloud = first(page).locator("[data-choice=icloud]");
  await icloud.click();
  await expect(icloud).toBeFocused();
  await expect(home(page)).toHaveCount(0);
  await expect(first(page).getByRole("alert")).toHaveCount(0);
  await fake(page, "cancelPicker", false);
  await icloud.click();
  await expect(home(page)).toBeVisible();
  expect((await fake<SyncStatus>(page, "syncStatus")).folder).toBe("iCloud Drive › Kata");
});

test("icloud_drive_turned_off_says_so_and_keeps_the_choice", async ({ page }) => {
  await page.goto("/?library=new");
  await expect(first(page)).toBeVisible();
  await fake(page, "icloudOff", true);
  await first(page).locator("[data-choice=icloud]").click();
  await expect(first(page).locator("[data-first-problem]")).toHaveText(
    "iCloud Drive is off on this device. Turn it on in System Settings, then choose it again, or choose another folder.",
  );
  await expect(home(page)).toHaveCount(0);
});

test("joining_a_folder_shows_its_cards_coming_in_on_home", async ({ page }) => {
  await page.goto("/?library=new");
  await first(page).locator("[data-choice=icloud]").click();
  await expect(home(page)).toBeVisible();
  await fake(page, "setSync", { kind: "syncing", applied: 12_000, claimed: 35_000 } satisfies SyncState);
  await expect(home(page).locator("[data-joining]")).toHaveText("Bringing in your cards… 12,000 of 35,000 changes");
  await fake(page, "setSync", { kind: "waitingForIcloud" } satisfies SyncState);
  await expect(home(page).locator("[data-joining]")).toHaveText("Waiting for iCloud");
});

test("a_folder_with_no_cards_yet_says_so_and_names_it", async ({ page }) => {
  await page.goto("/?library=new");
  await first(page).locator("[data-choice=icloud]").click();
  const ready = home(page).locator("[data-ready]");
  // The folder's name is kept apart, so one in another script reads whole.
  await expect(ready).toContainText("Connected to \u2068iCloud Drive › Kata\u2069. No cards there yet.");
  await expect(ready.getByRole("button", { name: "New", exact: true })).toBeVisible();
});

test("cards_still_being_read_in_are_never_said_to_be_missing", async ({ page }) => {
  await page.goto("/?library=new");
  await first(page).locator("[data-choice=icloud]").click();
  await expect(home(page).locator("[data-joining]")).toContainText("No cards there yet");
  // Reading the library takes a while, as with many cards.
  await holdDecks(page);
  const deck = await fake<string>(page, "createDeck", "Made-up arrivals", null);
  await fake(page, "addCard", deck, "basic", "Made-up question", "Made-up answer");
  await fake(page, "setSync", { kind: "synced" } satisfies SyncState, { lastOkMs: Date.now() + 1, broughtMs: Date.now() + 1 });
  await expect(home(page).locator("[data-joining]")).toHaveText("Bringing in your cards…");
  await letDecksGo(page);
  await expect(home(page).locator("[data-deck] [data-name]", { hasText: "Made-up arrivals" })).toBeVisible();
});

test("cards_a_later_round_hides_are_still_waited_for", async ({ page }) => {
  // The round that brought the cards is over, and one that brought nothing
  // has followed it, before Home looks.
  await page.goto("/?library=new");
  await first(page).waitFor();
  await holdDecks(page);
  await first(page).locator("[data-choice=icloud]").click();
  await expect(home(page).locator("[data-joining]")).toHaveText("Looking for your cards…");
  // It goes on saying so for as long as the library is being read.
  await fake(page, "setSync", { kind: "synced" } satisfies SyncState, { lastOkMs: Date.now() + 1 });
  await homeLooks(page);
  await expect(home(page).locator("[data-joining]")).toHaveText("Looking for your cards…");
  await letDecksGo(page);
  await expect(home(page).locator("[data-joining]")).toContainText("No cards there yet");
});

test("cards_coming_in_are_waited_for_whatever_round_follows", async ({ page }) => {
  await page.goto("/?library=new");
  await first(page).locator("[data-choice=icloud]").click();
  const said = home(page).locator("[data-joining]");
  await expect(said).toContainText("No cards there yet");
  await holdDecks(page);
  const deck = await fake<string>(page, "createDeck", "Made-up arrivals", null);
  await fake(page, "addCard", deck, "basic", "Made-up question", "Made-up answer");
  const now = Date.now();
  await fake(page, "setSync", { kind: "synced" } satisfies SyncState, { lastOkMs: now + 1, broughtMs: now + 1 });
  await expect(said).toHaveText("Bringing in your cards…");
  // A round that brought nothing, while they are still being read.
  await fake(page, "setSync", { kind: "synced" } satisfies SyncState, { lastOkMs: now + 2 });
  await homeLooks(page);
  await expect(said).toHaveText("Bringing in your cards…");
  await letDecksGo(page);
  await expect(home(page).locator("[data-deck] [data-name]", { hasText: "Made-up arrivals" })).toBeVisible();
});

test("a_round_s_cards_are_read_though_it_came_during_another_read", async ({ page }) => {
  await page.goto("/?library=new");
  await first(page).waitFor();
  await holdDecks(page);
  await first(page).locator("[data-choice=icloud]").click();
  await expect(home(page).locator("[data-joining]")).toHaveText("Looking for your cards…");
  // Changes come, then a round with none, all during the first read.
  const now = Date.now();
  await fake(page, "setSync", { kind: "synced" } satisfies SyncState, { lastOkMs: now + 1, broughtMs: now + 1 });
  await homeLooks(page);
  await fake(page, "setSync", { kind: "synced" } satisfies SyncState, { lastOkMs: now + 2 });
  await homeLooks(page);
  const reads = page.evaluate(
    () =>
      new Promise<number>((done) => {
        const k = (window as unknown as { kataFake: { decks: (day: unknown) => Promise<unknown> } }).kataFake;
        const read = k.decks.bind(k);
        k.decks = (day) => {
          done(1);
          return read(day);
        };
      }),
  );
  await letDecksGo(page);
  expect(await reads, "the library is read again for them").toBe(1);
  await expect(home(page).locator("[data-joining]")).toContainText("No cards there yet");
});

test("a_folder_that_couldnt_all_be_read_is_never_said_to_be_empty", async ({ page }) => {
  await page.goto("/?library=new");
  await first(page).locator("[data-choice=icloud]").click();
  const said = home(page).locator("[data-joining]");
  await expect(said).toContainText("No cards there yet");
  await fake(page, "setSync", { kind: "synced" } satisfies SyncState, { unread: true });
  await expect(said).toContainText("Kata couldn't read everything there, so some cards may be missing.");
  await expect(said).not.toContainText("No cards there yet");
});

test("an_empty_library_is_read_again_only_when_there_is_reason_to", async ({ page }) => {
  await page.goto("/?library=new");
  await first(page).locator("[data-choice=icloud]").click();
  await expect(home(page).locator("[data-joining]")).toContainText("No cards there yet");
  await page.evaluate(() => {
    const w = window as unknown as { kataFake: { decks: (day: unknown) => Promise<unknown> }; asked: number; fails: boolean };
    const read = w.kataFake.decks.bind(w.kataFake);
    w.asked = 0;
    w.fails = false;
    w.kataFake.decks = (day) => {
      w.asked += 1;
      return w.fails ? Promise.reject(new Error("made up")) : read(day);
    };
  });
  const asked = () => page.evaluate(() => (window as unknown as { asked: number }).asked);
  // Rounds that bring nothing: the iPhone runs one every few seconds.
  for (let round = 1; round <= 2; round += 1) {
    await fake(page, "setSync", { kind: "synced" } satisfies SyncState, { lastOkMs: Date.now() + round });
    await homeLooks(page);
  }
  expect(await asked()).toBe(0);
  // A read that failed is tried again without waiting for another round.
  await page.evaluate(() => ((window as unknown as { fails: boolean }).fails = true));
  await fake(page, "setSync", { kind: "synced" } satisfies SyncState, { lastOkMs: Date.now() + 10, broughtMs: Date.now() + 10 });
  await expect(home(page).locator("[data-joining]")).toHaveText("Bringing in your cards…");
  await expect.poll(asked).toBeGreaterThan(1);
  await page.evaluate(() => ((window as unknown as { fails: boolean }).fails = false));
  await expect(home(page).locator("[data-joining]")).toContainText("No cards there yet");
});

test("archived_decks_are_said_to_be_archived_not_missing", async ({ page }) => {
  await page.goto("/?library=new");
  await first(page).locator("[data-choice=icloud]").click();
  const deck = await fake<string>(page, "createDeck", "Made-up deck", null);
  await fake(page, "setArchived", "deck", deck, true);
  await fake(page, "setSync", { kind: "synced" } satisfies SyncState, { lastOkMs: Date.now() + 1, broughtMs: Date.now() + 1 });
  await expect(home(page).locator("[data-joining]")).toHaveText("All your decks are archived.");
});

test("sync_in_trouble_is_said_on_an_empty_home", async ({ page }) => {
  await page.goto("/?library=new");
  await first(page).locator("[data-choice=icloud]").click();
  await fake(page, "setSync", { kind: "newerKata" } satisfies SyncState);
  await expect(home(page).locator("[data-joining]")).toHaveText("Kata on another device is newer. Update Kata to keep syncing.");
  await fake(page, "setSync", { kind: "folderGone" } satisfies SyncState);
  await expect(home(page).locator("[data-joining]")).toHaveText("The sync folder is missing, or looks new. See Sync and backups.");
});

test("a_library_with_cards_never_asks", async ({ page }) => {
  await page.goto("/");
  await expect(home(page).locator("[data-deck]").first()).toBeVisible();
  await expect(first(page)).toHaveCount(0);
});

test("cards_that_come_in_show_on_home_without_leaving_it", async ({ page }) => {
  await page.goto("/?library=new");
  await first(page).locator("[data-choice=icloud]").click();
  await expect(home(page).locator("[data-ready]")).toContainText("No cards there yet");
  // A round brings in another device's deck, as the folder's changes would.
  const deck = await fake<string>(page, "createDeck", "Made-up arrivals", null);
  await fake(page, "addCard", deck, "basic", "Made-up question", "Made-up answer");
  await fake(page, "setSync", { kind: "synced" } satisfies SyncState, { lastOkMs: Date.now() + 1, broughtMs: Date.now() + 1 });
  await expect(home(page).locator("[data-deck] [data-name]", { hasText: "Made-up arrivals" })).toBeVisible();
});
