// SPDX-License-Identifier: AGPL-3.0-or-later
// The stand-in's imports keep the core's rules the screens show: what a row
// is known by, and how a card that stays is shown.
import { expect, test } from "vitest";
import type { ImportId, PlanOptions } from "./api";
import { FakeCore } from "./fake";
import { type Chosen, placed } from "./fake-import-table";

const words = (text: string) => new File([text], "words.csv");
const rowsOf = (core: FakeCore, id: ImportId) => core.importRows(id, ["words"], 0, 10);

async function importAll(core: FakeCore, file: File, options: PlanOptions = {}): Promise<void> {
  const id = await core.importFile(file);
  const plan = await core.importPlan(id, options);
  await core.importStart(id, plan.version);
  while ((await core.importProgress(id)).state !== "done");
}

test("a row is known again by its words, whatever its tags became", async () => {
  const core = new FakeCore();
  await importAll(core, words("Term,Definition,Tags\nhola,hello,greeting\n"));
  const id = await core.importFile(words("Term,Definition,Tags\nhola,hello,changed\nadios,bye,\n"));
  const plan = await core.importPlan(id, {});
  expect(plan.cards).toBe(1);
  expect(plan.skipped).toEqual([{ why: "alreadyHere", count: 1 }]);
  expect((await rowsOf(core, id)).map((r) => [r.state, r.takes])).toEqual([["same", false], ["new", true]]);
});

test("rows given twice are told apart, and any cloze makes a cloze card", async () => {
  const core = new FakeCore();
  const id = await core.importFile(words("Term,Definition\nuno,\nuno,\nThe {{c2::femur}},\n"));
  const options: PlanOptions = { roles: ["back", "front"] };
  await core.importPlan(id, options);
  expect(new Set((await rowsOf(core, id)).map((r) => r.key)).size).toBe((await rowsOf(core, id)).length);
  await core.importPlan(id, {});
  expect((await rowsOf(core, id)).at(-1)?.kind).toBe("cloze");
});

test("a package's cards that stay show the tags they have here, and no reading of their text", async () => {
  const core = new FakeCore();
  await importAll(core, new File(["made-up"], "made-up.apkg"), { decks: [{ path: [], row: { tags: { mine: "add" } } }] });
  const id = await core.importFile(new File(["made-up"], "made-up.apkg"));
  await core.importPlan(id, { again: "addNewOnly", decks: [{ path: [], row: { tags: { other: "add" } } }] });
  const rows = await core.importRows(id, ["Made-up anatomy", "Muscles"], 0, 10);
  const stays = rows.filter((r) => !r.takes);
  expect(stays.length).toBeGreaterThan(0);
  for (const row of stays) {
    expect(row.text).toBeNull();
    const names = row.tags.map((t) => t.name);
    expect(names).toContain("mine");
    expect(names).not.toContain("other");
  }
});

const MADE_UP = "made-up.apkg";
const BONES = ["Made-up anatomy", "Bones"];
const everyCard = async (core: FakeCore, id: ImportId) =>
  (await Promise.all([["Made-up anatomy"], BONES, ["Made-up anatomy", "Muscles"]].map((path) => core.importRows(id, path, 0, 50)))).flat();

test("a cloze made typed asks for what was hidden, and keeps its back as extra", async () => {
  const core = new FakeCore();
  const id = await core.importFile(words("Term,Definition\nThe {{c2::femur}} meets the {{c1::hip::joint}},A note\n"));
  await core.importPlan(id, { decks: [{ path: [], row: { kind: "typed" } }] });
  const key = (await rowsOf(core, id))[0]?.key ?? "";
  expect(await core.importCard(id, ["words"], key)).toMatchObject({ kind: "typed", back: "hip, femur", extra: "A note" });
  await core.importPlan(id, { decks: [{ path: [], row: { kind: "basic" } }] });
  expect(await core.importCard(id, ["words"], key)).toMatchObject({ kind: "basic", back: "The femur meets the hip", extra: "A note" });
});

test("cards that stay aren't read by where fields go now, and show what they are here", async () => {
  const core = new FakeCore();
  await importAll(core, new File(["made-up"], MADE_UP));
  const id = await core.importFile(new File(["made-up"], MADE_UP));
  await core.importPlan(id, { again: "addNewOnly", fields: { 1: ["out", "out"] } });
  const stays = (await everyCard(core, id)).filter((r) => !r.takes && r.state !== "skipped");
  expect(stays.length).toBeGreaterThan(10);
  expect(stays.every((r) => r.front !== "")).toBe(true);
  expect((await core.importCard(id, BONES, "anki:8"))?.front).toBe("Made-up question 8");
});

test("cards left out before are new when the file is imported again", async () => {
  const core = new FakeCore();
  await importAll(core, new File(["made-up"], MADE_UP), { decks: [{ path: BONES, row: { include: false } }] });
  const id = await core.importFile(new File(["made-up"], MADE_UP));
  await core.importPlan(id, {});
  expect(new Set((await core.importRows(id, BONES, 0, 50)).map((r) => r.state))).toEqual(new Set(["new"]));
});

test("a row the same as another still is, whatever is chosen for it", async () => {
  const core = new FakeCore();
  const id = await core.importFile(words("Term,Definition,Source\nThe {{c1::femur}},A note,one\nThe {{c1::femur}},A note,two\n"));
  const roles: PlanOptions["roles"] = ["front", "back", "skip"];
  expect((await core.importPlan(id, { roles })).cards).toBe(1);
  const key = (await rowsOf(core, id))[0]?.key ?? "";
  expect((await core.importPlan(id, { roles, cards: { [key]: { kind: "basic" } } })).cards).toBe(1);
});

test("a deck in no collection joins one of its name only if the file's cards there came from it", () => {
  const nothing = { collection: () => undefined } as unknown as Chosen;
  const at = (path: string[]) => path.join("\u0000");
  const goes = (paths: string[][], from: string[], there: string[]) => placed(paths, nothing, "nowhere", new Map([[at(from), { id: null, there }]]), new Set(["A"])).decks.get(at(["A"]))?.there;
  // The cards in "A" here came from another of the file's decks.
  expect(goes([["A"], ["X", "Y"]], ["X", "Y"], ["A", "Y"])).toEqual(["A 2"]);
  // They came from one inside it.
  expect(goes([["A", "C"]], ["A", "C"], ["A"])).toEqual(["A"]);
});

test("an import says where its decks are as it ends, not only where they were sent", async () => {
  const core = new FakeCore();
  const elsewhere = await core.createCollection("Elsewhere");
  const id = await core.importFile(words("Term,Definition\nhola,hello\n"));
  const plan = await core.importPlan(id, { decks: [{ path: [], row: { collection: { name: "Spanish" } } }] });
  await core.importStart(id, plan.version);
  await core.importProgress(id);
  await core.moveDecks([core.deckNamed("words") ?? ""], null, elsewhere);
  const run = await core.importProgress(id);
  if (run.state !== "done") throw new Error(run.state);
  expect(run.summary.nowIn).toEqual([{ id: elsewhere, name: "Elsewhere" }]);
  expect(run.summary.collections.map((c) => c.id)).not.toContain(elsewhere);
});

test("rows given the same words by themselves are one card", async () => {
  const core = new FakeCore();
  const id = await core.importFile(new File(["uno\t\tn1\nuno\t\tn2\n"], "words.tsv"));
  const roles: PlanOptions["roles"] = ["front", "back", "skip"];
  await core.importPlan(id, { roles });
  const rows = await rowsOf(core, id);
  const settled = Object.fromEntries(rows.map((r) => [r.key, { why: "emptyBack" as const, settle: { keep: { back: { words: "mine" } } } }]));
  const plan = await core.importPlan(id, { roles, settled });
  expect([rows.length, plan.cards, plan.skipped]).toEqual([2, 1, [{ why: "repeat", count: 1 }]]);
});

test("a row given twice is one card, whatever the first is given", async () => {
  const core = new FakeCore();
  const id = await core.importFile(new File(["uno\t\tn1\nuno\t\tn1\n"], "words.tsv"));
  const roles: PlanOptions["roles"] = ["front", "back", "skip"];
  await core.importPlan(id, { roles });
  const [row] = await rowsOf(core, id);
  await core.importPlan(id, { roles, settled: { [row?.key ?? ""]: { why: "emptyBack", settle: { keep: { back: { words: "mine" } } } } } });
  expect(await rowsOf(core, id)).toHaveLength(1);
});
