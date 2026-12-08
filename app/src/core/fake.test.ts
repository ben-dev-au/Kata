// SPDX-License-Identifier: AGPL-3.0-or-later
// The fake's own made-up data behaves as a real library would.
import { expect, test } from "vitest";
import { FakeCore, SCREENSHOT } from "./fake";

function today(): number {
  const day = new Date();
  day.setHours(0, 0, 0, 0);
  return day.getTime();
}

test("good on every card asked never loses mastered ones", async () => {
  const core = new FakeCore(SCREENSHOT);
  const [deck] = await core.decks(today());
  if (!deck) throw new Error("no deck");
  const page = await core.study({ scope: { kind: "deck", deck: deck.id }, mode: "flip", dayStart: today(), cards: null }, null, 500);
  expect(page.prompts.length).toBeGreaterThan(0);
  for (const asked of page.prompts) {
    await core.review(asked.view.prompt, "good", "flip", 1_000);
  }
  const after = (await core.decks(today())).find((d) => d.id === deck.id);
  expect(after?.mastered).toBeGreaterThanOrEqual(deck.mastered);
});

test("a deleted deck is gone to naming and moving, and failed elsewhere, as in the core", async () => {
  const core = new FakeCore(SCREENSHOT);
  const [deck] = await core.decks(today());
  if (!deck) throw new Error("no deck");
  core.deleteDeck(deck.id);
  const kind = (p: Promise<unknown>) => p.then(() => "saved", (e: { detail?: { kind?: string } }) => e.detail?.kind);
  expect(await kind(core.renameDeck(deck.id, "Elsewhere"))).toBe("gone");
  expect(await kind(core.moveDeck(deck.id, null))).toBe("gone");
  expect(await kind(core.setDeckLanguage(deck.id, "rust"))).toBe("gone");
  expect(await kind(core.addCards(deck.id, [{ kind: "basic", front: "a", back: "b", extra: "", choices: [] }]))).toBe("failed");
});

test("collections sort by name ignoring case, as in the core", async () => {
  const core = new FakeCore({ collections: ["Zebra", "apple"] });
  expect((await core.collections()).map((c) => c.name)).toEqual(["apple", "Zebra"]);
});
