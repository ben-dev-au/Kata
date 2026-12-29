// SPDX-License-Identifier: AGPL-3.0-or-later
// Cards that lack something, settled as the screen does, on the stand-in
// core: a made-up package with two Basic cards lacking a side, two pictures
// whose hidden parts are lost, and a type with nowhere for its back.
import { expect, test } from "vitest";
import type { ImportPlan, SkipWhy } from "../core/api";
import { FakeCore } from "../core/fake";
import type { RowRef } from "./choices";
import { ImportFlow } from "./flow.svelte";
import { askAgain, asBefore, kept, settleAll, settleOne, setTypeKind, tickCard, tickDeck, toggleField, undoAll } from "./settle";

const BONES = ["Made-up anatomy", "Bones"];
const WORDS = { type: "5", why: "emptyBack" } as const;
const PICTURES = { type: "4", why: "imageOcclusion" } as const;
/** The word list's fields: Word, Reading, Meaning, Level. */
const MEANING = 2;

async function gaps(): Promise<{ flow: ImportFlow; plan: () => ImportPlan; type: () => ImportPlan["types"][number]; ask: (type: string, why: SkipWhy) => string }> {
  const flow = new ImportFlow(new FakeCore(), () => Promise.resolve());
  await flow.chooseFile(new File(["made-up"], "gaps.apkg"));
  const plan = () => flow.plan as ImportPlan;
  return {
    flow,
    plan,
    type: () => plan().types.find((t) => t.id === "5") as ImportPlan["types"][number],
    /** How the group stands: those still asked, of its cards, and how many were settled together. */
    ask: (type, why) => {
      const group = plan().checks.find((g) => g.type === type && g.why === why);
      return group === undefined ? "none" : `${String(group.asks)} of ${String(group.cards)} ${String(group.together)}`;
    },
  };
}

const card = (name: string): RowRef & { card: string } => ({ path: BONES, card: `anki:gap-${name}` });
const left = (plan: ImportPlan) => (plan.rows[0]?.total ?? 0) - plan.cards;

test("cards that lack something wait, by what they lack", async () => {
  const { plan, ask } = await gaps();
  expect(plan().checks.map((g) => [g.type, g.why, g.asks])).toEqual([["1", "emptyBack", 1], ["1", "emptyFront", 1], ["4", "imageOcclusion", 2], ["5", "emptyBack", 12]]);
  expect(plan().cards).toBe(24);
  // The one note that can't be read at all is no card to settle.
  expect(plan().skipped).toEqual([{ why: "imageOcclusion", count: 1 }]);
  expect(ask("5", "emptyBack")).toBe("12 of 12 0");
});

test("one card is settled by itself, and taken back", async () => {
  const { flow, plan, ask } = await gaps();
  await flow.choose((c) => settleOne(c, card("word-0"), WORDS, kept("emptyBack", { field: MEANING })));
  expect([ask("5", "emptyBack"), plan().cards]).toEqual(["11 of 12 0", 25]);
  await flow.choose((c) => settleOne(c, card("back"), { type: "1", why: "emptyBack" }, "out"));
  expect([ask("1", "emptyBack"), plan().cards]).toEqual(["0 of 1 0", 25]);
  await flow.choose((c) => askAgain(askAgain(c, card("word-0"), WORDS), card("back"), { type: "1", why: "emptyBack" }));
  expect([ask("5", "emptyBack"), ask("1", "emptyBack"), plan().cards]).toEqual(["12 of 12 0", "1 of 1 0", 24]);
  expect(flow.choices.settled.size, "nothing is left said").toBe(0);
});

test("a field for all of a type fills its side, but for a card with nothing in it", async () => {
  const { flow, plan, type, ask } = await gaps();
  const use = kept("emptyBack", { field: MEANING });
  await flow.choose((c) => settleAll(c, type(), WORDS, use));
  expect(type().fields.map((f) => f.side)).toEqual(["front", "out", "back", "tags"]);
  expect([ask("5", "emptyBack"), plan().cards]).toEqual(["1 of 12 11", 35]);
  // One taken back out is asked about by itself, and goes back with the rest.
  await flow.choose((c) => askAgain(c, card("word-3"), WORDS));
  expect(ask("5", "emptyBack")).toBe("2 of 12 10");
  await flow.choose((c) => settleAll(c, type(), WORDS, "out"));
  expect([ask("5", "emptyBack"), plan().cards]).toEqual(["0 of 12 12", 35]);
  await flow.choose((c) => undoAll(c, type(), WORDS));
  expect([ask("5", "emptyBack"), plan().cards]).toEqual(["12 of 12 0", 24]);
  expect(flow.choices.fields).toEqual({});
});

test("a card settled by itself keeps that whatever its type does", async () => {
  const { flow, plan, type, ask } = await gaps();
  await flow.choose((c) => settleOne(c, card("word-0"), WORDS, kept("emptyBack", { words: "my own" })));
  await flow.choose((c) => settleAll(c, type(), WORDS, "out"));
  expect([ask("5", "emptyBack"), plan().cards]).toEqual(["0 of 12 11", 25]);
  expect((await flow.look(BONES, "anki:gap-word-0"))?.back).toBe("my own");
});

test("pictures are kept whole, together, and put back as they were", async () => {
  const { flow, plan, ask } = await gaps();
  const before = flow.choices;
  await flow.choose((c) => settleAll(c, plan().types.find((t) => t.id === "4"), PICTURES, kept("imageOcclusion", null)));
  expect([ask("4", "imageOcclusion"), plan().cards]).toEqual(["0 of 2 2", 26]);
  await flow.choose((c) => asBefore(c, before));
  expect([ask("4", "imageOcclusion"), plan().cards]).toEqual(["2 of 2 0", 24]);
});

test("ticking what was left out always brings it back to be settled", async () => {
  const { flow, plan, type, ask } = await gaps();
  const all = left(plan());
  await flow.choose((c) => settleOne(settleAll(c, type(), WORDS, "out"), card("back"), { type: "1", why: "emptyBack" }, "out"));
  const rows = await flow.cards(BONES, 0, 50);
  const word = rows.find((r) => r.key === "anki:gap-word-0");
  expect([word?.included, word?.check?.stands]).toEqual([false, "left"]);
  if (word === undefined) return;
  await flow.choose((c) => tickCard(c, plan(), BONES, word, true));
  expect(ask("5", "emptyBack")).toBe("1 of 12 11");
  expect(plan().rows.find((r) => r.path.at(-1) === "Bones")?.tick).toBe("some");
  await flow.choose((c) => tickDeck(c, plan(), BONES, true));
  expect([ask("5", "emptyBack"), ask("1", "emptyBack")]).toEqual(["12 of 12 0", "1 of 1 0"]);
  expect(plan().rows.find((r) => r.path.at(-1) === "Bones")?.tick).toBe("on");
  expect(left(plan())).toBe(all);
});

test("a type left out comes back where a deck or card is ticked, and its kind gives way to a deck's", async () => {
  const { flow, plan, type } = await gaps();
  await flow.choose((c) => setTypeKind(c, "1", "out"));
  const out = plan().cards;
  expect(out).toBeLessThan(10);
  await flow.choose((c) => tickDeck(c, plan(), BONES, true));
  expect(plan().cards).toBeGreaterThan(out);
  await flow.choose((c) => setTypeKind(c, "5", "typed"));
  expect(type().kind).toBe("typed");
  await flow.choose((c) => toggleField(c, type(), MEANING, "back"));
  expect(type().fields[MEANING]?.side).toBe("back");
  await flow.choose((c) => toggleField(c, type(), MEANING, "back"));
  expect(flow.choices.fields, "as it usually is").toEqual({});
});
