// SPDX-License-Identifier: AGPL-3.0-or-later
// What opening found of the writes kept from quitting anyway is said once,
// calmly, on screen: a file set aside, or a kept edit another change stood
// against.
import { flushSync, mount, unmount } from "svelte";
import { expect, test } from "vitest";
import type { NotAppliedWhy, OpeningNotice } from "../core/api";
import { FakeCore } from "../core/fake";
import { Library } from "./library.svelte";
import OpeningNoticeView from "./OpeningNotice.svelte";
import { OpeningNotices, told } from "./opening.svelte";

const FILE = "unsaved-writes.not-applied.json";
/** Where a named file is: never a path, which would name the person's own folders. */
const AFTER = "in Kata's data folder.";

test("a file set aside is named in Kata's data folder", () => {
  const notice: OpeningNotice = { kind: "setAside", file: "unsaved-writes.unreadable-1.json" };
  expect(told(notice)).toEqual({ words: "Some changes from last time couldn't be read, so Kata set them aside as", file: notice.file, after: AFTER });
});

test("a file of kept writes, all saved, that couldn't be removed is named", () => {
  expect(told({ kind: "notRemoved", file: "unsaved-writes.json" })).toEqual({
    words: "Your changes from last time are all saved, but Kata couldn't remove",
    file: "unsaved-writes.json",
    after: AFTER,
  });
});

test("a file of kept changes that couldn't be taken in is named, left for later", () => {
  expect(told({ kind: "leftAsItWas", file: "unsaved-writes.batch-1.json" })).toEqual({
    words: "Some changes from last time couldn't be saved yet. Kata left them as they were in",
    file: "unsaved-writes.batch-1.json",
    after: AFTER,
  });
});

test("kept changes that wait for a folder Kata can hold alone are said so, calmly", () => {
  expect(told({ kind: "keptWaiting" })).toEqual({
    words: "Some changes from last time are waiting to be saved. Kata saves them the next time it opens with its data folder to itself.",
    file: null,
    after: "",
  });
});

test("kept writes still being saved are said so, calmly", () => {
  expect(told({ kind: "stillSaving" })).toEqual({ words: "Some changes from last time are still being saved.", file: null, after: "" });
});

test("waiting for a kata command to finish before opening is said", () => {
  expect(told({ kind: "waitedForCommand", finished: true })).toEqual({
    words: "Kata waited for a kata command or an assistant to finish with your cards before it opened, so the two didn't change them at once.",
    file: null,
    after: "",
  });
  expect(told({ kind: "waitedForCommand", finished: false })).toEqual({
    words: "A kata command or an assistant was still working on your cards after 15 seconds, so Kata opened anyway. If it was an import, look for cards added twice.",
    file: null,
    after: "",
  });
});

test("still saving is said until the kept writes are written, then what that found", async () => {
  const specs = [{ name: "Capitals", collection: null, cards: 1, due: 0, mastered: 0, reviewedToday: 0 }];
  const first = new FakeCore({ specs });
  const [card = ""] = (await first.browse({ text: "", deck: null, state: null }, null, 1)).rows.map((r) => r.id);
  const read = await first.cardForEdit(card);
  first.failWrites(true);
  await first.editCardLater(card, "editor-a", read?.seen ?? "", { front: "La France" });
  await first.requestQuit();
  await first.quitAnyway();
  const core = new FakeCore({ specs, unsaved: first.kept ?? [], writesFail: true, changedElsewhere: { [card]: "Francia" } });
  const notices = new OpeningNotices(core);
  await notices.read();
  expect(notices.shown).toEqual([{ kind: "stillSaving" }]);
  core.failWrites(false);
  await core.retryWrites();
  await expect.poll(() => notices.shown.map((n) => n.kind)).toEqual(["editNotApplied"]);
});

test("an edit not written names the card, says why, and where the edit is", () => {
  const notice = (why: NotAppliedWhy, front = "Francia", keptIn: string | null = FILE): OpeningNotice => ({ kind: "editNotApplied", front, why, keptIn });
  expect(told(notice("changedElsewhere"))).toEqual({
    words: "“Francia” was changed elsewhere, so Kata kept that change rather than your edit from last time. Your edit is saved in",
    file: FILE,
    after: AFTER,
  });
  expect(told(notice("changedElsewhere", "Francia", null))).toEqual({
    words: "“Francia” was changed elsewhere, so Kata kept that change rather than your edit from last time.",
    file: null,
    after: "",
  });
  expect(told(notice("cardDeleted"))).toEqual({
    words: "“Francia” was deleted elsewhere, so your edit to it from last time wasn't applied. Your edit is saved in",
    file: FILE,
    after: AFTER,
  });
  expect(told(notice("deckDeleted"))).toEqual({
    words: "Your edit to “Francia” from last time moved it to a deck that was deleted elsewhere, so Kata left the card as it was. Your edit is saved in",
    file: FILE,
    after: AFTER,
  });
  // A card with no front to name it by.
  expect(told(notice("cardDeleted", "")).words).toMatch(/^A card was deleted elsewhere, so your edit to it/);
});

test("what opening found is read once, and goes when put away", async () => {
  const notices = new OpeningNotices(new FakeCore({ decks: 1, cards: 1, unsaved: "unreadable" }));
  expect(notices.shown).toEqual([]);
  await notices.read();
  expect(notices.shown.map((n) => n.kind)).toEqual(["setAside"]);
  await notices.read();
  expect(notices.shown).toHaveLength(1);
  notices.putAway();
  expect(notices.shown).toEqual([]);
});

test("a library that couldn't be opened has nothing to tell", async () => {
  const notices = new OpeningNotices(new FakeCore({ failure: "damaged" }));
  await notices.read();
  expect(notices.shown).toEqual([]);
});

test("on screen: said once the library opens, naming the file, until put away", async () => {
  const target = document.createElement("div");
  const shown = mount(OpeningNoticeView, { target, props: { library: new Library(new FakeCore({ decks: 1, cards: 1, unsaved: "unreadable" })) } });
  await expect.poll(() => target.querySelector("[data-opening-notice]")).not.toBeNull();
  const notice = target.querySelector("[data-opening-notice]");
  expect(notice?.closest('[role="status"]')).not.toBeNull();
  expect(notice?.querySelector("p")?.textContent).toMatch(/^Some changes from last time couldn't be read, so Kata set them aside as unsaved-writes\.unreadable-\d+\.json in Kata's data folder\.$/);
  expect(notice?.querySelector("code")?.textContent).toMatch(/^unsaved-writes\.unreadable-\d+\.json$/);
  target.querySelector<HTMLButtonElement>("[data-opening-notice] button")?.click();
  flushSync();
  expect(target.querySelector("[data-opening-notice]")).toBeNull();
  void unmount(shown);
});

test("once the kept writes still being saved are written, the library is read again, so its counts are right", async () => {
  const specs = [{ name: "Capitals", collection: null, cards: 1, due: 0, mastered: 0, reviewedToday: 0 }];
  const first = new FakeCore({ specs });
  const [card = ""] = (await first.browse({ text: "", deck: null, state: null }, null, 1)).rows.map((r) => r.id);
  first.failWrites(true);
  await first.review({ card, key: "front" }, "good", "flip", 1_000);
  await first.requestQuit();
  await first.quitAnyway();
  const core = new FakeCore({ specs, unsaved: first.kept ?? [], writesFail: true });
  const library = new Library(core);
  await library.load();
  expect(library.decks[0]?.reviewedToday).toBe(0);
  const target = document.createElement("div");
  const shown = mount(OpeningNoticeView, { target, props: { library } });
  await expect.poll(() => target.querySelector("[data-opening-notice]")).not.toBeNull();
  const changes = library.changes;
  core.failWrites(false);
  await core.retryWrites();
  await expect.poll(() => library.decks[0]?.reviewedToday).toBe(1);
  expect(library.changes).toBeGreaterThan(changes);
  void unmount(shown);
});
