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

test.each(["not json", "{}", '[null, 3, {"file": 4}]', '[{"file":"words.csv","rows":[null,{}],"fields":{}}]', '[{"file":"words.csv","rows":[{"path":["words"],"card":null,"row":null}],"fields":{"1":3}}]'])("what is kept but damaged is ignored: %s", async (kept) => {
  localStorage.setItem("kata.import.choices", kept);
  const flow = new ImportFlow(new FakeCore(), () => Promise.resolve());
  await flow.chooseFile(new File(["Term,Definition\nhola,hello\n"], "words.csv"));
  expect(flow.stage).toBe("plan");
  expect(flow.recalled).toBe(false);
});

test("a new collection is kept by the name it was given, so a stopped import goes on to it", async () => {
  const core = new FakeCore();
  const study = await core.createCollection("Study");
  await core.setArchived("collection", study, true);
  const flow = await choosing(core, "large.apkg");
  await flow.choose((c) => set(c, EVERYTHING, "collection", { name: "Study" }));
  expect(flow.plan?.collections.map((c) => c.name)).toEqual(["Study 2"]);
  expect(setOn(flow.choices, EVERYTHING)).toEqual({ collection: { name: "Study 2" } });
  core.pauseImportAfter(1);
  await flow.start();
  await vi.waitFor(() => expect(flow.run?.state === "running" && flow.run.done).toBe(500), { timeout: 5_000 });
  await flow.stop();
  await vi.waitFor(() => expect(flow.stage).toBe("done"), { timeout: 5_000 });
  const again = await choosing(core, "large.apkg");
  const made = (await core.collections()).find((c) => c.name === "Study 2");
  expect(setOn(again.choices, EVERYTHING)).toEqual({ collection: { id: made?.id } });
});

test("what each column holds is kept only for a file with the same headings", async () => {
  const core = new FakeCore();
  const csv = (heads: string) => new File([`${heads}\nhola,hello\n`], "words.csv");
  const read = async (heads: string) => {
    const flow = new ImportFlow(core, () => Promise.resolve());
    await flow.chooseFile(csv(heads));
    return flow;
  };
  const flow = await read("Term,Definition");
  await flow.role(0, "back");
  await flow.role(1, "front");
  await importing(flow);
  expect((await read("Term,Definition")).plan?.columns?.roles).toEqual(["back", "front"]);
  const other = await read("Question,Answer");
  expect(other.recalled).toBe(false);
  expect(other.plan?.columns?.roles).toEqual(["front", "back"]);
});

test("what is damaged among the choices kept is left out, and an import still ends", async () => {
  const good = { file: "words.csv", rows: [{ path: [], card: null, row: { kind: "typed" } }], fields: {} };
  const damaged = [
    { file: "other.csv", rows: [], fields: null },
    { file: "other.csv", rows: [null], fields: {} },
    { file: "other.csv", rows: [{ path: "x", card: null, row: {} }], fields: {} },
    { file: "other.csv", rows: [{ path: [], card: null, row: null }], fields: {} },
    { file: "other.csv", rows: [], fields: { 1: null } },
    { file: "other.csv", rows: [], fields: {}, columns: { names: null, roles: [] } },
    null,
  ];
  localStorage.setItem("kata.import.choices", JSON.stringify([...damaged, good]));
  const flow = new ImportFlow(new FakeCore(), () => Promise.resolve());
  await flow.chooseFile(new File(["Term,Definition\nhola,hello\n"], "words.csv"));
  expect(setOn(flow.choices, EVERYTHING)).toEqual({ kind: "typed" });
  await importing(flow);
  expect(JSON.parse(localStorage.getItem("kata.import.choices") ?? "")).toEqual([good]);
});

test("a stopped import goes on to its collection though that was archived since", async () => {
  const core = new FakeCore();
  const flow = await choosing(core, "large.apkg");
  await flow.choose((c) => set(c, EVERYTHING, "collection", { name: "Study" }));
  core.pauseImportAfter(1);
  await flow.start();
  await vi.waitFor(() => expect(flow.run?.state === "running" && flow.run.done).toBe(500), { timeout: 5_000 });
  await flow.stop();
  await vi.waitFor(() => expect(flow.stage).toBe("done"), { timeout: 5_000 });
  const study = (await core.collections()).find((c) => c.name === "Study")?.id ?? "";
  await core.setArchived("collection", study, true);
  const again = await choosing(core, "large.apkg");
  expect(setOn(again.choices, EVERYTHING)).toEqual({ collection: { id: study } });
});

test("Start fresh lets go of columns and fields too", async () => {
  const core = new FakeCore();
  const flow = await choosing(core);
  await flow.choose((c) => ({ ...c, fields: { 1: ["back", "front"] } }));
  await importing(flow);
  const again = await choosing(core);
  expect(again.recalled).toBe(true);
  const real = core.importPlan.bind(core);
  core.importPlan = () => Promise.reject(new CoreError({ kind: "unreadable", message: "No." }));
  await again.startFresh();
  expect(again.recalled, "still set, as the plan couldn't be made").toBe(true);
  core.importPlan = real;
  await again.startFresh();
  expect(again.recalled).toBe(false);
});

test("Start fresh, then another choice at once, says nothing is as last time", async () => {
  const core = new FakeCore();
  const flow = await choosing(core);
  await flow.choose((c) => set(c, BONES, "kind", "typed"));
  await importing(flow);
  const again = await choosing(core);
  expect(again.recalled).toBe(true);
  await Promise.all([again.startFresh(), again.choose((c) => set(c, EVERYTHING, "kind", "reversed"))]);
  expect(setOn(again.choices, BONES)).toEqual({});
  expect(again.recalled).toBe(false);
});

test("what was kept is used though Archived can't be read", async () => {
  const core = new FakeCore();
  const flow = await choosing(core);
  await flow.choose((c) => set(c, BONES, "kind", "typed"));
  await importing(flow);
  core.archived = () => Promise.reject(new Error("no"));
  const again = await choosing(core);
  expect(setOn(again.choices, BONES)).toEqual({ kind: "typed" });
});

test("the line about last time goes only once those choices do", async () => {
  const core = new FakeCore();
  const flow = await choosing(core);
  await flow.choose((c) => set(c, BONES, "kind", "typed"));
  await importing(flow);
  const real = core.importPlan.bind(core);
  // Nothing can be planned for a while: what was chosen is still set.
  const again = await choosing(core);
  core.importPlan = () => Promise.reject(new Error("no"));
  await Promise.all([again.startFresh(), again.choose((c) => set(c, EVERYTHING, "kind", "reversed"))]);
  core.importPlan = real;
  await again.choose((c) => set(c, EVERYTHING, "text", "markdown"));
  expect(setOn(again.choices, BONES)).toEqual({ kind: "typed" });
  expect(again.recalled).toBe(true);
  // Pressed twice, the second failing: they are gone all the same.
  const first = again.startFresh();
  core.importPlan = () => Promise.reject(new Error("no"));
  await Promise.all([first, again.startFresh()]);
  expect(setOn(again.choices, BONES)).toEqual({});
  expect(again.recalled).toBe(false);
});

test("Start fresh, then a column at once, starts from the columns as the file has them", async () => {
  const core = new FakeCore();
  const paste = async () => {
    const flow = new ImportFlow(core, () => Promise.resolve());
    await flow.chooseFile(new File(["one,two,three\nfour,five,six\n"], "words.csv"));
    return flow;
  };
  const flow = await paste();
  const read = flow.plan?.columns?.roles ?? [];
  await flow.role(0, "back");
  await flow.role(1, "front");
  await importing(flow);
  const again = await paste();
  expect(again.recalled).toBe(true);
  await Promise.all([again.startFresh(), again.role(2, "skip")]);
  expect(again.choices.roles).toEqual([...read.slice(0, 2), "skip"]);
  // Fresh twice about a change, the second still unanswered when a third fails.
  const real = core.importPlan.bind(core);
  const waiting: ((well: boolean) => void)[] = [];
  core.importPlan = async (id, options) => {
    if (!(await new Promise<boolean>((resolve) => waiting.push(resolve)))) throw new Error("no");
    return real(id, options);
  };
  const asks = [again.startFresh(), again.role(2, "back"), again.startFresh(), again.startFresh()];
  for (const at of [0, 1]) waiting[at]?.(true);
  await Promise.all(asks.slice(0, 2));
  waiting[3]?.(false);
  await asks[3];
  asks.push(again.role(1, "skip"));
  for (const at of [2, 4]) waiting[at]?.(true);
  await Promise.all(asks);
  expect(again.choices.roles).toEqual([read[0], "skip", read[2]]);
});

test("Start fresh is for good, once the plan is made without what was chosen", async () => {
  const core = new FakeCore();
  const flow = await choosing(core);
  await flow.choose((c) => set(c, BONES, "kind", "typed"));
  await importing(flow);
  const again = await choosing(core);
  const real = core.importPlan.bind(core);
  core.importPlan = () => Promise.reject(new Error("no"));
  await again.startFresh();
  core.importPlan = real;
  const still = await choosing(core);
  expect(still.recalled, "the plan couldn't be made").toBe(true);
  await still.startFresh();
  expect((await choosing(core)).recalled).toBe(false);
});

/** `flow` started, and stopped once `cards` are written. */
async function stoppedAfter(core: FakeCore, flow: ImportFlow, cards: number): Promise<void> {
  core.pauseImportAfter(cards / 500);
  await flow.start();
  await vi.waitFor(() => expect(flow.run?.state === "running" && flow.run.done).toBe(cards), { timeout: 5_000 });
  await flow.stop();
  await vi.waitFor(() => expect(flow.stage).toBe("done"), { timeout: 5_000 });
}

test("an import stopped before its first card keeps what was chosen for it", async () => {
  const core = new FakeCore();
  const flow = await choosing(core, "large.apkg");
  await flow.choose((c) => set(set(c, BONES, "kind", "typed"), EVERYTHING, "collection", { name: "Study" }));
  await stoppedAfter(core, flow, 0);
  const again = await choosing(core, "large.apkg");
  expect(again.recalled).toBe(true);
  expect(setOn(again.choices, BONES)).toEqual({ kind: "typed" });
  expect(setOn(again.choices, EVERYTHING)).toEqual({ collection: { name: "Study" } });
});

test("a stopped import goes on to the collection it made, though another took the name first", async () => {
  const core = new FakeCore();
  const flow = await choosing(core, "large.apkg");
  await flow.choose((c) => set(c, EVERYTHING, "collection", { name: "Study" }));
  const real = core.importProgress.bind(core);
  core.importProgress = async (id) => {
    const run = await real(id);
    // Made as "Study 2", as the core does when the name is gone.
    return run.state === "done" ? { ...run, summary: { ...run.summary, collections: run.summary.collections.map((c) => ({ ...c, name: "Study 2" })) } } : run;
  };
  await stoppedAfter(core, flow, 500);
  const made = flow.summary?.collections[0]?.id;
  expect(made).toBeDefined();
  await core.createCollection("Study");
  const all = await core.collections();
  core.collections = () => Promise.resolve(all.map((c) => (c.id === made ? { ...c, name: "Study 2" } : c)));
  const again = await choosing(core, "large.apkg");
  expect(setOn(again.choices, EVERYTHING)).toEqual({ collection: { id: made } });
});

test("a deck none of whose cards came in is still sent where it was", async () => {
  const core = new FakeCore();
  const flow = await choosing(core);
  await flow.choose((c) => set(set(c, EVERYTHING, "collection", { name: "Study" }), BONES, "collection", { name: "Later" }));
  const real = core.importProgress.bind(core);
  core.importProgress = async (id) => {
    const run = await real(id);
    // Each of its cards was too large.
    return run.state === "done" ? { ...run, summary: { ...run.summary, collections: run.summary.collections.filter((c) => c.name !== "Later") } } : run;
  };
  await importing(flow);
  const again = await choosing(core);
  expect(setOn(again.choices, EVERYTHING)).toEqual({});
  expect(setOn(again.choices, BONES).collection).toBeDefined();
});
