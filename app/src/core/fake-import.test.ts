// SPDX-License-Identifier: AGPL-3.0-or-later
// The stand-in's imports keep the core's rules the screens show: what a row
// is known by, and how a card that stays is shown.
import { expect, test } from "vitest";
import type { ImportId, PlanOptions } from "./api";
import { FakeCore } from "./fake";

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
