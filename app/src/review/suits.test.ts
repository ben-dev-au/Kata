// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { FakeCore } from "../core/fake";
import { todayInfo } from "../nav/day";
import { FOUR_ANSWERS, NO_SHORT_ANSWERS, whyNot } from "./suits";

const DAY = todayInfo();

async function deckOf(cards: [string, string][]): Promise<[FakeCore, string]> {
  const core = new FakeCore({ specs: [] });
  const deck = await core.createDeck("Words", null);
  for (const [front, back] of cards) {
    core.addCard(deck, "basic", front, back);
  }
  return [core, deck];
}

test("a deck of long answers suits no practice mode", async () => {
  const long = "x".repeat(61);
  const [core, deck] = await deckOf([
    ["One", long],
    ["Two", `${long}y`],
  ]);
  expect(await whyNot(core, deck, DAY)).toEqual({ typed: NO_SHORT_ANSWERS, multiple_choice: NO_SHORT_ANSWERS, match: NO_SHORT_ANSWERS });
});

test("multiple choice needs four different answers", async () => {
  const [core, deck] = await deckOf([
    ["One", "uno"],
    ["Two", "dos"],
  ]);
  expect(await whyNot(core, deck, DAY)).toEqual({ multiple_choice: FOUR_ANSWERS });
});

test("a deck of short answers suits every mode", async () => {
  const [core, deck] = await deckOf([
    ["One", "uno"],
    ["Two", "dos"],
    ["Three", "tres"],
    ["Four", "cuatro"],
  ]);
  expect(await whyNot(core, deck, DAY)).toEqual({});
});
