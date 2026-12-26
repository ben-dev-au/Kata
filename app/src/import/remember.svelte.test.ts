// SPDX-License-Identifier: AGPL-3.0-or-later
// A file imported again starts from what was chosen for it, where that
// still holds, and never gets stuck on it.
import { beforeEach, expect, test, vi } from "vitest";
import { CoreError, type ImportId, type PlanOptions } from "../core/api";
import { FakeCore } from "../core/fake";
import { EVERYTHING, set, setOn, tick, type RowRef } from "./choices";
import { ImportFlow } from "./flow.svelte";

const BONES: RowRef = { path: ["Made-up anatomy", "Bones"], card: null };
const file = (name = "made-up.apkg") => new File(["made-up"], name);

beforeEach(() => localStorage.clear());

async function choosing(core: FakeCore, name?: string): Promise<ImportFlow> {
  const flow = new ImportFlow(core, () => Promise.resolve());
  await flow.chooseFile(file(name));
  expect(flow.stage).toBe("plan");
  return flow;
}

async function importing(flow: ImportFlow): Promise<void> {
  await flow.start();
  await vi.waitFor(() => expect(flow.stage).toBe("done"), { timeout: 5_000 });
}

test("a file imported again keeps its kinds and ticks, and leaves its decks where they are now", async () => {
  const core = new FakeCore();
  const flow = await choosing(core);
  await flow.choose((c) => tick(set(set(c, EVERYTHING, "collection", { name: "Study" }), BONES, "kind", "typed"), { path: BONES.path, card: "anki:8" }, false));
  await importing(flow);
  expect(flow.summary?.collections.map((c) => c.name)).toEqual(["Study"]);

  const again = await choosing(core);
  expect(again.recalled).toBe(true);
  expect(setOn(again.choices, BONES)).toEqual({ kind: "typed" });
  expect(setOn(again.choices, { path: BONES.path, card: "anki:8" })).toEqual({ include: false });
  expect(setOn(again.choices, EVERYTHING)).toEqual({});

  await again.startFresh();
  expect(again.recalled).toBe(false);
  expect(again.choices.rows.size).toBe(0);
});

test("a file stopped part way goes on to the collections it was sent to", async () => {
  const core = new FakeCore();
  const flow = await choosing(core, "large.apkg");
  await flow.choose((c) => set(set(c, EVERYTHING, "collection", { name: "Study" }), BONES, "collection", { name: "Later" }));
  core.pauseImportAfter(1);
  await flow.start();
  await vi.waitFor(() => expect(flow.run?.state === "running" && flow.run.done).toBe(500), { timeout: 5_000 });
  await flow.stop();
  await vi.waitFor(() => expect(flow.stage).toBe("done"), { timeout: 5_000 });
  const again = await choosing(core, "large.apkg");
  const study = (await core.collections()).find((c) => c.name === "Study");
  // Made by the import that was stopped: joined, not made twice.
  expect(setOn(again.choices, EVERYTHING)).toEqual({ collection: { id: study?.id } });
  expect(setOn(again.choices, BONES).collection).toBeDefined();
});

test("a new export of the same collection is known by its name without the date", async () => {
  const core = new FakeCore();
  const flow = await choosing(core, "collection-2026-01-02@03-04-05.colpkg");
  await flow.choose((c) => set(c, BONES, "kind", "reversed"));
  await importing(flow);
  localStorage.setItem("kata.other", "x");
  const kept = localStorage.getItem("kata.import.choices") ?? "";
  expect(JSON.parse(kept)).toMatchObject([{ file: "collection-.colpkg" }]);
});

test("nothing chosen keeps nothing, and a first import never recalls", async () => {
  const core = new FakeCore();
  await importing(await choosing(core));
  expect(localStorage.getItem("kata.import.choices")).toBeNull();
  const flow = await choosing(core, "other.apkg");
  await flow.choose((c) => set(c, BONES, "kind", "typed"));
  await importing(flow);
  // The same file on a library without its cards.
  expect((await choosing(new FakeCore(), "other.apkg")).recalled).toBe(false);
});

test("choices kept that no longer plan are let go, and the file still opens", async () => {
  const core = new FakeCore();
  const flow = await choosing(core);
  await flow.choose((c) => set(c, BONES, "kind", "typed"));
  await importing(flow);
  const real = core.importPlan.bind(core);
  core.importPlan = (id: ImportId, options: PlanOptions) => ((options.decks ?? []).length > 0 ? Promise.reject(new CoreError({ kind: "badInput", message: "no" })) : real(id, options));
  const again = await choosing(core);
  expect(again.recalled).toBe(false);
  expect(again.problem).toBe("");
});

test.each(["not json", "{}", '[null, 3, {"file": 4}]'])("what is kept but damaged is ignored: %s", async (kept) => {
  localStorage.setItem("kata.import.choices", kept);
  const flow = new ImportFlow(new FakeCore(), () => Promise.resolve());
  await flow.chooseFile(new File(["Term,Definition\nhola,hello\n"], "words.csv"));
  expect(flow.stage).toBe("plan");
  expect(flow.recalled).toBe(false);
});
