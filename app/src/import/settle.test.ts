// SPDX-License-Identifier: AGPL-3.0-or-later
// Cards that lack something, settled as the screen does, on the stand-in
// core: a made-up package with two Basic cards lacking a side, two pictures
// whose hidden parts are lost, and a type with nowhere for its back.
import { expect, test } from "vitest";
import type { ImportPlan, SettleChoice, SkipWhy } from "../core/api";
import { FakeCore } from "../core/fake";
import { NONE, type Choices, type RowRef } from "./choices";
import { ImportFlow } from "./flow.svelte";
import { askAgain, kept, settleAll as settleGroup, settleOne, setTypeKind, takeBack, tickCard, tickDeck, toggleField, undoAll } from "./settle";

const BONES = ["Made-up anatomy", "Bones"];
const WORDS = { type: "5", why: "emptyBack" } as const;
const PICTURES = { type: "4", why: "imageOcclusion" } as const;
/** The word list's fields: Word, Reading, Meaning, Level. */
const MEANING = 2;

async function gaps(file = "gaps.apkg"): Promise<{ flow: ImportFlow; plan: () => ImportPlan; type: () => ImportPlan["types"][number]; ask: (type: string, why: SkipWhy) => string }> {
  const flow = new ImportFlow(new FakeCore(), () => Promise.resolve());
  await flow.chooseFile(new File(["made-up"], file));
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

/** As the screen settles all of a group: with those of it something was said of by themselves. */
const settleAll = (plan: ImportPlan) => (choices: Choices, type: ImportPlan["types"][number] | undefined, group: { type: string; why: SkipWhy }, settle: SettleChoice) =>
  settleGroup(choices, type, { ...group, alone: plan.checks.find((g) => g.type === group.type && g.why === group.why)?.alone ?? [] }, settle);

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
  await flow.choose((c) => settleAll(plan())(c, type(), WORDS, use));
  expect(type().fields.map((f) => f.side)).toEqual(["front", "out", "back", "tags"]);
  expect([ask("5", "emptyBack"), plan().cards]).toEqual(["1 of 12 11", 35]);
  // One taken back out is asked about by itself, and goes back with the rest.
  await flow.choose((c) => askAgain(c, card("word-3"), WORDS));
  expect(ask("5", "emptyBack")).toBe("2 of 12 10");
  await flow.choose((c) => settleAll(plan())(c, type(), WORDS, "out"));
  // The one taken out is left out as said now, though the field would do for it.
  expect([ask("5", "emptyBack"), plan().cards]).toEqual(["0 of 12 11", 34]);
  await flow.choose((c) => undoAll(c, type(), WORDS));
  // Those settled together, and no other.
  expect([ask("5", "emptyBack"), plan().cards]).toEqual(["11 of 12 0", 24]);
  expect(flow.choices.fields).toEqual({});
});

test("a card settled by itself keeps that whatever its type does", async () => {
  const { flow, plan, type, ask } = await gaps();
  await flow.choose((c) => settleOne(c, card("word-0"), WORDS, kept("emptyBack", { words: "my own" })));
  await flow.choose((c) => settleAll(plan())(c, type(), WORDS, "out"));
  expect([ask("5", "emptyBack"), plan().cards]).toEqual(["0 of 12 11", 25]);
  expect((await flow.look(BONES, "anki:gap-word-0"))?.back).toBe("my own");
});

test("pictures are kept whole, together, and put back as they were", async () => {
  const { flow, plan, ask } = await gaps();
  const before = flow.choices;
  await flow.choose((c) => settleAll(plan())(c, plan().types.find((t) => t.id === "4"), PICTURES, kept("imageOcclusion", null)));
  expect([ask("4", "imageOcclusion"), plan().cards]).toEqual(["0 of 2 2", 26]);
  const back = takeBack(before, flow.choices);
  // What was chosen in between stays: a deck's kind, and another card's.
  await flow.choose((c) => settleOne(setTypeKind(c, "5", "typed"), card("back"), { type: "1", why: "emptyBack" }, "out"));
  await flow.choose(back);
  expect([ask("4", "imageOcclusion"), ask("1", "emptyBack"), plan().cards]).toEqual(["2 of 2 0", "0 of 1 0", 24]);
  expect(flow.choices.types).toEqual({ "5": { kind: "typed" } });
});

test("settling the rest leaves those settled before them as they are", async () => {
  const { flow, plan, ask } = await gaps();
  // By a field a deck's own type has for something else: some hold nothing there.
  const all = (settle: SettleChoice) => flow.choose((c) => settleAll(plan())(c, undefined, WORDS, settle));
  await all(kept("emptyBack", { field: MEANING }));
  expect([ask("5", "emptyBack"), plan().cards]).toEqual(["1 of 12 11", 35]);
  await all("out");
  expect([ask("5", "emptyBack"), plan().cards]).toEqual(["0 of 12 12", 35]);
  expect((await flow.look(BONES, "anki:gap-word-0"))?.back).toBe("meaning 1");
  await flow.choose((c) => undoAll(c, undefined, WORDS));
  expect([ask("5", "emptyBack"), plan().cards, flow.choices.groups]).toEqual(["12 of 12 0", 24, []]);
});

test("ticking a deck brings back what was left out, not what was kept", async () => {
  const { flow, plan, ask } = await gaps();
  await flow.choose((c) => settleAll(plan())(c, undefined, WORDS, kept("emptyBack", { field: MEANING })));
  await flow.choose((c) => settleAll(plan())(c, undefined, WORDS, "out"));
  await flow.choose((c) => tickDeck(c, plan(), BONES, true));
  expect([ask("5", "emptyBack"), plan().cards]).toEqual(["1 of 12 11", 35]);
});

test("cards left out stay to be settled though some taken back were kept", async () => {
  const { flow, plan, type, ask } = await gaps();
  const use = kept("emptyBack", { field: MEANING });
  await flow.choose((c) => settleAll(plan())(c, type(), WORDS, "out"));
  await flow.choose((c) => askAgain(askAgain(c, card("word-0"), WORDS), card("word-1"), WORDS));
  // Kept for those two alone, though the whole type lacks a back.
  await flow.choose((c) => settleAll(plan())(c, type(), WORDS, use));
  expect([ask("5", "emptyBack"), plan().cards]).toEqual(["0 of 12 10", 26]);
  await flow.choose((c) => tickDeck(c, plan(), BONES, true));
  expect([ask("5", "emptyBack"), plan().cards]).toEqual(["10 of 12 0", 26]);
});

test("a field kept for those taken back leaves one with nothing in it to be settled", async () => {
  const { flow, plan, type, ask } = await gaps();
  await flow.choose((c) => settleAll(plan())(c, type(), WORDS, "out"));
  // The last word has no meaning.
  await flow.choose((c) => askAgain(askAgain(c, card("word-0"), WORDS), card("word-11"), WORDS));
  await flow.choose((c) => settleAll(plan())(c, type(), WORDS, kept("emptyBack", { field: MEANING })));
  expect([ask("5", "emptyBack"), plan().cards]).toEqual(["1 of 12 10", 25]);
  // The ten left out go back, and the one kept stays.
  await flow.choose((c) => undoAll(c, type(), WORDS));
  expect([ask("5", "emptyBack"), plan().cards]).toEqual(["11 of 12 0", 25]);
});

test("a card given its front isn't left out with the others that lack a back, and can be", async () => {
  const { flow, plan, type, ask } = await gaps("both gaps.apkg");
  const both = card("both");
  await flow.choose((c) => settleAll(plan())(c, type(), WORDS, "out"));
  await flow.choose((c) => settleOne(c, both, { type: "5", why: "emptyFront" }, kept("emptyFront", { field: 1 })));
  expect(ask("5", "emptyBack")).toBe("1 of 13 12");
  await flow.choose((c) => settleAll(plan())(c, type(), WORDS, "out"));
  const row = (await flow.cards(BONES, 0, 50)).find((r) => r.key === both.card);
  expect(row?.check?.stands).toBe("left");
  // Taken back, nothing is said of it: it goes with those lacking a front.
  await flow.choose((c) => askAgain(c, both, { type: "5", why: row?.check?.why ?? "emptyBack" }));
  await flow.choose((c) => settleAll(plan())(c, type(), { type: "5", why: "emptyFront" }, "out"));
  expect([ask("5", "emptyFront"), plan().cards]).toEqual(["0 of 1 1", 24]);
});

test("cards given their front together aren't left out with those that lack a back, and can be", async () => {
  const { flow, plan, type, ask } = await gaps("two both gaps.apkg");
  const FRONT = { type: "5", why: "emptyFront" } as const;
  await flow.choose((c) => settleAll(plan())(c, type(), WORDS, "out"));
  await flow.choose((c) => settleAll(plan())(c, type(), FRONT, kept("emptyFront", { field: 1 })));
  expect([ask("5", "emptyBack"), plan().cards]).toEqual(["2 of 14 12", 24]);
  const back = flow.choices;
  await flow.choose((c) => settleAll(plan())(c, type(), WORDS, kept("emptyBack", { field: MEANING })));
  expect(plan().cards).toBe(26);
  await flow.choose(() => back);
  await flow.choose((c) => settleAll(plan())(c, type(), WORDS, "out"));
  expect([ask("5", "emptyBack"), plan().cards]).toEqual(["0 of 14 14", 24]);
  // Taken back, the order they were said in is too.
  await flow.choose(takeBack(back, flow.choices));
  expect([flow.choices.groups, ask("5", "emptyBack")]).toEqual([back.groups, "2 of 14 12"]);
  await flow.choose((c) => settleAll(plan())(c, type(), WORDS, "out"));
  await flow.choose((c) => undoAll(c, type(), WORDS));
  expect(ask("5", "emptyBack")).toBe("14 of 14 0");
});

test("a deck ticked brings back what was left out by itself there, and nothing in another", async () => {
  const { flow, plan, type } = await gaps();
  const muscles = { path: ["Made-up anatomy", "Muscles"], card: "anki:made-up" };
  await flow.choose((c) => settleAll(plan())(c, type(), WORDS, "out"));
  const ticked = tickDeck(settleOne(flow.choices, muscles, WORDS, "out"), plan(), muscles.path, true);
  // Asked about by itself: with no choice of its own it would be left out with those of the other deck.
  expect([ticked.settled.get(muscles.card)?.settle, ticked.groups]).toEqual(["asked", flow.choices.groups]);
  const alone = tickDeck(settleOne(NONE, muscles, WORDS, "out"), plan(), muscles.path, true);
  expect(alone.settled.size).toBe(0);
});

/** Every other word is in Muscles, the last of them with no meaning. */
const MUSCLES = ["Made-up anatomy", "Muscles"];
async function standing(flow: ImportFlow, path: string[]): Promise<string[]> {
  return [...new Set((await flow.cards(path, 0, 50)).filter((r) => r.type === WORDS.type).map((r) => r.check?.stands ?? "none"))];
}

test("a deck ticked asks about its own cards, and those left out with them in another stay out", async () => {
  const { flow, plan, type, ask } = await gaps("split gaps.apkg");
  const stands = async () => [...(await standing(flow, BONES)), ...(await standing(flow, MUSCLES))];
  await flow.choose((c) => settleAll(plan())(c, type(), WORDS, "out"));
  expect(await stands()).toEqual(["left", "left"]);
  await flow.choose((c) => tickDeck(c, plan(), BONES, true));
  expect([await stands(), ask("5", "emptyBack")]).toEqual([["asks", "left"], "6 of 12 6"]);
  // Kept, only those asked about are: the type's field would bring in the others too.
  await flow.choose((c) => settleAll(plan())(c, type(), WORDS, kept("emptyBack", { field: MEANING })));
  expect([await stands(), flow.choices.fields]).toEqual([["kept", "left"], {}]);
  // One of the others taken back is asked about by itself, and one here goes back with the rest.
  await flow.choose((c) => tickDeck(c, plan(), MUSCLES, true));
  expect(await stands()).toEqual(["kept", "kept", "asks"]);
  await flow.choose((c) => undoAll(c, type(), WORDS));
  expect(ask("5", "emptyBack")).toBe("12 of 12 0");
});

test("the deck around those ticked asks about them all, and nothing is said of the group any more", async () => {
  const { flow, plan, type } = await gaps("split gaps.apkg");
  await flow.choose((c) => settleAll(plan())(c, type(), WORDS, "out"));
  await flow.choose((c) => tickDeck(c, plan(), BONES, true));
  expect(flow.choices.groups).toEqual([{ ...WORDS, settle: "out", except: [BONES] }]);
  await flow.choose((c) => tickDeck(c, plan(), ["Made-up anatomy"], true));
  expect([await standing(flow, BONES), await standing(flow, MUSCLES)]).toEqual([["asks"], ["asks"]]);
  expect(flow.choices.groups).toEqual([]);
});

test("a card settled by itself keeps that though a column chosen since completes it", async () => {
  for (const [settle, comes] of [["out", []], [kept("emptyBack", { words: "my answer" }), ["my answer"]]] as const) {
    const flow = new ImportFlow(new FakeCore(), () => Promise.resolve());
    await flow.pasteText("one\tfirst answer\ntwo\tsecond answer\n");
    await flow.role(1, "skip");
    const row = async () => (await flow.cards(flow.plan?.rows.at(-1)?.path ?? [], 0, 5))[0];
    const { key } = (await row()) ?? { key: "" };
    const path = flow.plan?.rows.at(-1)?.path ?? [];
    await flow.choose((c) => settleOne(c, { path, card: key }, { type: "", why: "emptyBack" }, settle));
    await flow.role(1, "back");
    expect([(await row())?.included, flow.plan?.cards]).toEqual([comes.length > 0, comes.length + 1]);
    expect((await row())?.check?.stands).toBe(comes.length > 0 ? "kept" : "left");
    if (comes.length > 0) expect((await flow.look(path, key))?.back).toBe(comes[0]);
  }
});

test("a field chosen for one card takes the place of its type's", async () => {
  const { flow, plan, type } = await gaps();
  await flow.choose((c) => settleAll(plan())(c, type(), WORDS, kept("emptyBack", { field: MEANING })));
  await flow.choose((c) => settleOne(askAgain(c, card("word-0"), WORDS), card("word-0"), WORDS, kept("emptyBack", { field: 1 })));
  expect((await flow.look(BONES, "anki:gap-word-0"))?.back).toBe("wurd 1");
});

/** Made-up numbers, the same each time. */
function dice(seed: number): (sides: number) => number {
  let at = seed;
  return (sides) => {
    at = (at * 48_271) % 2_147_483_647;
    return at % sides;
  };
}

test("whatever is pressed, only the cards it speaks of change", async () => {
  const cards = async (flow: ImportFlow) => new Map((await flow.cards(BONES, 0, 50)).filter((r) => r.check !== null && r.type === WORDS.type).map((r) => [r.key, r.check]));
  for (let seed = 1; seed <= 40; seed += 1) {
    const { flow, plan, type } = await gaps();
    const roll = dice(seed);
    const said: string[] = [];
    for (let turn = 0; turn < 10; turn += 1) {
      const before = await cards(flow);
      const key = `anki:gap-word-${String(roll(12))}`;
      const stands = before.get(key)?.stands;
      const ref = { path: BONES, card: key };
      const all = roll(2) === 0;
      const settle = roll(2) === 0 ? "out" : kept("emptyBack", { field: roll(2) === 0 ? MEANING : 1 });
      const isTick = roll(6) === 0;
      const group = plan().checks.find((g) => g.type === WORDS.type);
      said.push(`${isTick ? "tick" : stands === "asks" ? JSON.stringify(settle) : "undo"} ${all ? "all" : key}`);
      let spoken = (at: string) => at === key;
      if (isTick) {
        spoken = (at) => before.get(at)?.stands === "left";
        await flow.choose((c) => tickDeck(c, plan(), BONES, true));
      } else if (stands === "asks") {
        if (all) spoken = (at) => before.get(at)?.stands === "asks";
        await flow.choose((c) => (all ? settleAll(plan())(c, type(), WORDS, settle) : settleOne(c, ref, WORDS, settle)));
      } else if (all && before.get(key)?.together === true) {
        spoken = (at) => before.get(at)?.together === true;
        expect([...before.keys()].filter(spoken), "the number on the button").toHaveLength(group?.together ?? 0);
        await flow.choose((c) => undoAll(c, type(), WORDS));
      } else await flow.choose((c) => askAgain(c, ref, WORDS));
      const after = await cards(flow);
      const changed = [...before.keys()].filter((at) => before.get(at)?.stands !== after.get(at)?.stands);
      expect(changed.filter((at) => !spoken(at)), `${String(seed)}: ${said.join(", ")}`).toEqual([]);
      const named = [...before.keys()].filter(spoken).map((at) => after.get(at)?.stands);
      if (isTick) expect(named, said.join(", ")).not.toContain("left");
      else if (stands !== "asks") expect(named.every((it) => it === "asks"), said.join(", ")).toBe(true);
      else if (settle === "out") expect(named.every((it) => it === "left"), said.join(", ")).toBe(true);
    }
  }
});

test("a card lacking both sides is kept once it's given each", async () => {
  const { flow, plan, ask } = await gaps("both gaps.apkg");
  expect(ask("5", "emptyFront")).toBe("1 of 1 0");
  await flow.choose((c) => settleOne(c, card("both"), { type: "5", why: "emptyFront" }, kept("emptyFront", { field: 1 })));
  expect([ask("5", "emptyFront"), ask("5", "emptyBack"), plan().cards]).toEqual(["none", "13 of 13 0", 24]);
  await flow.choose((c) => settleOne(c, card("both"), WORDS, kept("emptyBack", { field: MEANING })));
  expect(plan().cards).toBe(25);
  expect(await flow.look(BONES, "anki:gap-both")).toMatchObject({ front: "made-up reading", back: "made-up meaning" });
});

test("a card kept by itself comes in though its type is left out", async () => {
  const { flow, plan, type } = await gaps();
  await flow.choose((c) => setTypeKind(settleOne(c, card("word-0"), WORDS, kept("emptyBack", { words: "mine" })), "5", "out"));
  expect([plan().cards, type().lacks]).toEqual([25, null]);
  await flow.choose((c) => setTypeKind(c, "5", null));
  expect(flow.choices.types).toEqual({});
});

test("taking back what filled a side gives it the fields that usually do", async () => {
  const { flow, plan, ask } = await gaps();
  const basic = () => plan().types.find((t) => t.id === "1") as ImportPlan["types"][number];
  const [cards, usual] = [plan().cards, basic().fields.map((f) => f.side)];
  await flow.choose((c) => toggleField(c, basic(), 1, "back"));
  expect(basic().lacks).toBe("back");
  await flow.choose((c) => settleAll(plan())(c, basic(), { type: "1", why: "emptyBack" }, kept("emptyBack", { field: 0 })));
  await flow.choose((c) => undoAll(c, basic(), { type: "1", why: "emptyBack" }));
  expect([basic().fields.map((f) => f.side), plan().cards, ask("1", "emptyBack")]).toEqual([usual, cards, "1 of 1 0"]);
});

test("ticking what was left out always brings it back to be settled", async () => {
  const { flow, plan, type, ask } = await gaps();
  const all = left(plan());
  await flow.choose((c) => settleOne(settleAll(plan())(c, type(), WORDS, "out"), card("back"), { type: "1", why: "emptyBack" }, "out"));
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

test("a deck ticked asks about its cards unticked one by one, though those of its type are left out elsewhere", async () => {
  const { flow, plan, type, ask } = await gaps("split gaps.apkg");
  const muscles = ["Made-up anatomy", "Muscles"];
  const words = (await flow.cards(BONES, 0, 50)).filter((r) => r.type === "5");
  for (const word of words) await flow.choose((c) => tickCard(c, plan(), BONES, word, false));
  await flow.choose((c) => settleAll(plan())(c, type(), WORDS, "out"));
  expect(ask("5", "emptyBack")).toBe("0 of 12 6");
  await flow.choose((c) => tickDeck(c, plan(), BONES, true));
  expect(ask("5", "emptyBack"), "those in Muscles stay out").toBe("6 of 12 6");
  expect(plan().rows.find((r) => r.path.at(-1) === "Bones")?.tick).toBe("on");
  await flow.choose((c) => tickDeck(c, plan(), muscles, true));
  expect(ask("5", "emptyBack")).toBe("12 of 12 0");
});

test("a field given to a card's front isn't given to its back with the others", async () => {
  const { flow, plan, type, ask } = await gaps("both gaps.apkg");
  const reading = kept("emptyFront", { field: 1 });
  await flow.choose((c) => settleAll(plan())(settleOne(c, card("word-0"), WORDS, "out"), undefined, WORDS, kept("emptyBack", { field: 1 })));
  await flow.choose((c) => settleOne(c, card("both"), { type: "5", why: "emptyFront" }, reading));
  // It has its front, and is asked for a back of its own.
  expect([ask("5", "emptyFront"), type().lacks]).toEqual(["none", "back"]);
  const { notes } = await flow.notes({ type: "5", within: { lacking: "emptyBack" }, seek: { card: "anki:gap-both" } }, 0, 1);
  expect(notes[0]).toMatchObject({ key: "anki:gap-both", check: { stands: "asks" }, given: { front: { field: 1 } } });
});

test("a row left out by itself doesn't leave another like it to come in", async () => {
  const flow = new ImportFlow(new FakeCore(), () => Promise.resolve());
  await flow.chooseFile(new File(["uno\tone\nuno\tone\ndos\ttwo"], "words.tsv"));
  await flow.choose((c) => ({ ...c, roles: ["front", "skip"] }));
  const [row] = await flow.cards(["words"], 0, 5);
  const ref = { path: ["words"], card: row?.key ?? "" };
  await flow.choose((c) => settleOne(c, ref, { type: "", why: "emptyBack" }, "out"));
  await flow.choose((c) => ({ ...c, roles: ["front", "back"] }));
  expect([flow.plan?.cards, flow.plan?.skipped]).toEqual([1, [{ why: "repeat", count: 1 }]]);
  // It has a back by now, and isn't shown as one with none.
  expect(await flow.look(ref.path, ref.card)).toMatchObject({ back: "one", lacks: null });
});

test("a deck unticked and ticked again, or of a type left out, asks about its cards at the first press", async () => {
  for (const isTypeOut of [false, true]) {
    const { flow, plan, type, ask } = await gaps("split gaps.apkg");
    if (!isTypeOut) await flow.choose((c) => tickDeck(c, plan(), BONES, false));
    await flow.choose((c) => settleAll(plan())(c, type(), WORDS, "out"));
    if (isTypeOut) await flow.choose((c) => setTypeKind(c, "5", "out"));
    await flow.choose((c) => tickDeck(c, plan(), BONES, true));
    expect(ask("5", "emptyBack"), String(isTypeOut)).toBe(isTypeOut ? "6 of 6 0" : "6 of 12 6");
    if (isTypeOut) await flow.choose((c) => setTypeKind(c, "5", null));
    expect(ask("5", "emptyBack"), "those in Muscles are still left out").toBe("6 of 12 6");
  }
});

test("once each deck of a type is ticked, its cards aren't said to be left out any more", async () => {
  const { flow, plan, type, ask } = await gaps("split gaps.apkg");
  await flow.choose((c) => settleAll(plan())(c, type(), WORDS, "out"));
  await flow.choose((c) => tickDeck(c, plan(), BONES, true));
  expect(flow.choices.groups).toHaveLength(1);
  await flow.choose((c) => tickDeck(c, plan(), [...BONES.slice(0, -1), "Muscles"], true));
  expect(flow.choices.groups).toEqual([]);
  // So a field chosen for all of them is the type's own again.
  await flow.choose((c) => settleAll(plan())(c, type(), WORDS, kept("emptyBack", { field: MEANING })));
  expect([type()?.lacks, ask("5", "emptyBack")]).toEqual([null, "1 of 12 11"]);
});

test("settling all tells each card settled by itself what its fields hold now", async () => {
  const back = kept("emptyBack", { field: MEANING });
  const held = ["nothing", "words", "words", "nothing"];
  const front = { path: BONES, type: "5", why: "emptyFront" } as const;
  const { flow, plan, type } = await gaps("both gaps.apkg");
  const both = card("both");
  const settled = (choices: Choices) => choices.settled.get(both.card);
  await flow.choose((c) => settleAll(plan())(c, type(), WORDS, "out"));
  await flow.choose((c) => ({ ...c, groups: [...c.groups, { type: "5", why: "emptyFront", settle: kept("emptyFront", { field: 1 }) }] }));
  // Given its front with the others, it waits for its back by itself.
  expect(settled(settleAll(plan())(flow.choices, type(), WORDS, back))).toEqual({ path: BONES, ...WORDS, settle: back, held });
  // Said of it when its fields held something else.
  const before = (settle: SettleChoice): Choices => ({ ...flow.choices, settled: new Map([[both.card, { ...front, settle, held: ["words", "words", "nothing", "nothing"] }]]) });
  for (const settle of ["asked", "out"] as const) expect(settled(settleAll(plan())(before(settle), type(), WORDS, back))).toEqual({ path: BONES, ...WORDS, settle: back, held });
  // Of what it was given, only what the plan has it given stays.
  expect(settled(settleAll(plan())(before(kept("emptyFront", { field: 1 })), type(), WORDS, back))).toEqual({ path: BONES, ...WORDS, settle: { keep: { front: { field: 1 }, back: { field: MEANING } } }, held });
  expect(settled(settleAll(plan())(before(kept("emptyFront", { words: "mine" })), type(), WORDS, back))).toEqual({ path: BONES, ...WORDS, settle: back, held });
});
