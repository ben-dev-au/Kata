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

test("a reversed card is mastered only when both sides are", async () => {
  const core = new FakeCore({ specs: [] });
  const deck = await core.createDeck("Words", null);
  const card = core.addCard(deck, "reversed", "chat", "cat");
  const mastered = async () => (await core.decks(today())).find((d) => d.id === deck)?.mastered;
  for (let i = 0; i < 4; i += 1) {
    await core.review({ card, key: "front" }, "easy", "flip", 1_000);
  }
  // The front is strong; the back was never asked.
  expect(await mastered()).toBe(0);
  for (let i = 0; i < 4; i += 1) {
    await core.review({ card, key: "back" }, "easy", "flip", 1_000);
  }
  expect(await mastered()).toBe(1);
});

test("undoing one side of a reversed card keeps it unmastered while the other side is weak", async () => {
  const core = new FakeCore({ specs: [] });
  const deck = await core.createDeck("Words", null);
  const card = core.addCard(deck, "reversed", "chat", "cat");
  const mastered = async () => (await core.decks(today())).find((d) => d.id === deck)?.mastered;
  for (const key of ["front", "back"]) {
    for (let i = 0; i < 4; i += 1) {
      await core.review({ card, key }, "easy", "flip", 1_000);
    }
  }
  expect(await mastered()).toBe(1);
  const { review } = await core.review({ card, key: "front" }, "again", "flip", 1_000);
  await core.review({ card, key: "back" }, "again", "flip", 1_000);
  await core.retract(review);
  // The front is strong again; the back is still weak.
  expect(await mastered()).toBe(0);
});
