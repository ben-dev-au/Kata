// SPDX-License-Identifier: AGPL-3.0-or-later
// A file imported again starts from what was chosen for it, where that
// still holds, and never gets stuck on it.
import { beforeEach, expect, test, vi } from "vitest";
import { CoreError, type FieldHeld, type ImportId, type ImportPlan, type PlanOptions } from "../core/api";
import { FakeCore } from "../core/fake";
import { EVERYTHING, NONE, set, setOn, tick, type RowRef } from "./choices";
import { ImportFlow } from "./flow.svelte";
import { cameIn, recall, remember } from "./remember";
import { askAgain, settleAll, settleOne, toggleField } from "./settle";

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

test("no collection chosen for a deck holds after a stop, and is let go once the file is in", async () => {
  const core = new FakeCore();
  const flow = await choosing(core, "large.apkg");
  await flow.choose((c) => set(set(c, EVERYTHING, "collection", { name: "Study" }), BONES, "collection", "nowhere"));
  core.pauseImportAfter(1);
  await flow.start();
  await vi.waitFor(() => expect(flow.run?.state === "running" && flow.run.done).toBe(500), { timeout: 5_000 });
  await flow.stop();
  await vi.waitFor(() => expect(flow.stage).toBe("done"), { timeout: 5_000 });
  const again = await choosing(core, "large.apkg");
  expect(setOn(again.choices, BONES)).toEqual({ collection: "nowhere" });

  const other = new FakeCore();
  const whole = await choosing(other);
  await whole.choose((c) => set(set(c, EVERYTHING, "collection", "nowhere"), BONES, "kind", "typed"));
  await importing(whole);
  expect(whole.summary?.collections).toMatchObject([{ id: null, name: null }]);
  const later = await choosing(other);
  expect(setOn(later.choices, EVERYTHING)).toEqual({});
  expect(setOn(later.choices, BONES)).toEqual({ kind: "typed" });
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
    { file: "other.csv", rows: [], fields: {}, settled: [["1", { path: [], type: "", why: "emptyBack", settle: "out", held: "x" }]] },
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

/** A plan of the decks "A" and "B", each of two cards, going to `into` by its place in `collections`. */
function planned(collections: { id: string | null; name: string }[], into: [a: number, b: number], fresh: [a: number, b: number] = [2, 2]): ImportPlan {
  const row = (path: string[], value: number | null, isNew: number, total: number) => ({ path, fresh: isNew, cards: isNew, total, collection: { value, set: false, differ: 0 } });
  const rows = [row([], into[0] === into[1] ? into[0] : null, fresh[0] + fresh[1], 4), row(["A"], into[0], fresh[0], 2), row(["B"], into[1], fresh[1], 2)];
  return { file: "made-up.apkg", rows, collections, columns: null, again: {}, types: [], cardsAt: [] } as unknown as ImportPlan;
}

const A = { path: ["A"], card: null };
const B = { path: ["B"], card: null };

test("two new collections of names alike are told apart once an import is stopped", () => {
  const choices = set(set(NONE, A, "collection", { name: "Study" }), B, "collection", { name: "Study 2" });
  const plan = planned([{ id: null, name: "Study" }, { id: null, name: "Study 2" }], [0, 1]);
  remember(plan, choices);
  // Another took "Study" as it began.
  const went = [{ id: "a", name: "Study 2", at: 0 }, { id: "b", name: "Study 2 2", at: 1 }];
  cameIn(plan, went, false);
  const again = recall(plan, [{ id: "other", name: "Study" }, ...went]) ?? NONE;
  expect([setOn(again, A), setOn(again, B)]).toEqual([{ collection: { id: "a" } }, { collection: { id: "b" } }]);
});

test("a new collection isn't taken for one here with its name and a number", () => {
  const choices = set(set(NONE, A, "collection", { id: "bio-2" }), B, "collection", { name: "Biology" });
  const here = [{ id: "bio-2", name: "Biology 2" }];
  const plan = planned([...here, { id: null, name: "Biology" }], [0, 1]);
  remember(plan, choices);
  cameIn(plan, [{ id: "bio-2", name: "Biology 2", at: 0 }], false);
  expect(setOn(recall(plan, here) ?? NONE, B)).toEqual({ collection: { name: "Biology" } });
});

test("once a stopped import is finished, its decks are where their cards are", () => {
  const choices = set(set(NONE, A, "collection", { name: "Study" }), B, "collection", { name: "Other" });
  const first = planned([{ id: null, name: "Study" }, { id: null, name: "Other" }], [0, 1]);
  remember(first, choices);
  cameIn(first, [{ id: "s", name: "Study", at: 0 }], false);
  const here = [{ id: "s", name: "Study" }, { id: "o", name: "Other" }];
  const rest = planned([{ id: "s", name: "Study" }, { id: null, name: "Other" }], [0, 1], [0, 2]);
  const again = recall(rest, here.slice(0, 1)) ?? NONE;
  expect(setOn(again, A)).toEqual({ collection: { id: "s" } });
  remember(rest, again);
  cameIn(rest, [{ id: "o", name: "Other", at: 1 }], true);
  expect(recall(rest, here)).toBeNull();
});

test("everything's collection is let go once cards inside went elsewhere", () => {
  const choices = set(set(set(NONE, EVERYTHING, "collection", { name: "Study" }), A, "collection", { name: "Mine" }), B, "collection", { name: "Other" });
  const plan = planned([{ id: null, name: "Mine" }, { id: null, name: "Other" }], [0, 1]);
  remember(plan, choices);
  cameIn(plan, [{ id: "m", name: "Mine", at: 0 }, { id: "o", name: "Other", at: 1 }], true);
  expect(recall(plan, [])).toBeNull();
});

test("a collection a stopped import made and since deleted is made again", () => {
  const plan = planned([{ id: null, name: "Study" }], [0, 0]);
  remember(plan, set(NONE, EVERYTHING, "collection", { name: "Study" }));
  cameIn(plan, [{ id: "s", name: "Study", at: 0 }], false);
  expect(setOn(recall(plan, [{ id: "s", name: "Study" }]) ?? NONE, EVERYTHING)).toEqual({ collection: { id: "s" } });
  expect(setOn(recall(plan, []) ?? NONE, EVERYTHING)).toEqual({ collection: { name: "Study" } });
});

test("a collection made before a second stop is still made again by its name", () => {
  const first = planned([{ id: null, name: "Study" }, { id: null, name: "Other" }], [0, 1]);
  remember(first, set(set(NONE, A, "collection", { name: "Study" }), B, "collection", { name: "Other" }));
  const study = { id: "s", name: "Study" };
  cameIn(first, [{ ...study, at: 0 }], false);
  const rest = planned([study, { id: null, name: "Other" }], [0, 1], [1, 2]);
  remember(rest, recall(rest, [study]) ?? NONE);
  cameIn(rest, [{ ...study, at: 0 }], false);
  expect(setOn(recall(rest, []) ?? NONE, A)).toEqual({ collection: { name: "Study" } });
});

test("a deck not brought in is still sent where it was, whatever else went there", () => {
  const plan = planned([{ id: null, name: "Study" }], [0, 0]);
  const out = { ...plan, rows: plan.rows.map((row) => (row.path[0] === "A" ? { ...row, cards: 0 } : row)) };
  remember(out, set(set(NONE, A, "collection", { name: "Study" }), B, "collection", { name: "Study" }));
  cameIn(out, [{ id: "s", name: "Study", at: 0 }], true);
  const again = recall(out, [{ id: "s", name: "Study" }]) ?? NONE;
  expect([setOn(again, A), setOn(again, B)]).toEqual([{ collection: { id: "s" } }, {}]);
});

test("a collection not made yet isn't taken for another deck's of the same name", () => {
  const plan = planned([{ id: null, name: "Study" }, { id: null, name: "Study 2" }], [0, 1]);
  remember(plan, set(set(NONE, A, "collection", { name: "Study" }), B, "collection", { name: "Study 2" }));
  cameIn(plan, [{ id: "a", name: "Study 2", at: 0 }], false);
  const again = recall(plan, [{ id: "x", name: "Study" }, { id: "a", name: "Study 2" }]) ?? NONE;
  expect([setOn(again, A), setOn(again, B)]).toEqual([{ collection: { id: "a" } }, { collection: { name: "Study 2" } }]);
});

test.each([null, "Study", {}, { name: null }, []])("a damaged collection kept for a file (%j) stops nothing", (collection) => {
  localStorage.setItem("kata.import.choices", JSON.stringify([{ file: "made-up.apkg", begun: true, rows: [{ path: ["A"], card: null, row: { collection }, made: "Study" }], fields: {} }]));
  const plan = planned([{ id: null, name: "Study" }], [0, 0]);
  expect(recall(plan, [])).toBeNull();
  remember(plan, set(NONE, A, "collection", { name: "Study" }));
  expect(setOn(recall(plan, []) ?? NONE, A)).toEqual({ collection: { name: "Study" } });
});

test("what was chosen is there again after leaving before importing", async () => {
  const core = new FakeCore();
  const flow = await choosing(core);
  await flow.choose((c) => set(c, BONES, "kind", "typed"));
  await flow.leave();
  const again = await choosing(core);
  expect([again.recalled, setOn(again.choices, BONES).kind]).toEqual([true, "typed"]);
  // Let go of, and left once more: nothing comes back.
  await again.startFresh();
  await again.leave();
  expect((await choosing(core)).recalled).toBe(false);
});

test("fields chosen by their places are let go once the type has others", async () => {
  const core = new FakeCore();
  const flow = await choosing(core, "gaps.apkg");
  const list = (flow.plan as ImportPlan).types.find((t) => t.id === "5") as ImportPlan["types"][number];
  await flow.choose((c) => settleOne(toggleField(c, list, 2, "back"), { path: BONES.path, card: "anki:gap-word-11" }, { type: "5", why: "emptyBack" }, { keep: { back: { field: 1 } } }));
  remember(flow.plan as ImportPlan, flow.choices);
  const plan = flow.plan as ImportPlan;
  // Left out, or in one's own words: no place is meant.
  const words = { type: "5", why: "emptyBack" } as const;
  remember(plan, settleOne(settleOne(flow.choices, { path: BONES.path, card: "anki:gap-word-1" }, words, "out"), { path: BONES.path, card: "anki:gap-word-2" }, words, { keep: { back: { words: "mine" } } }));
  const same = recall(plan, []);
  expect([Object.keys(same?.fields ?? {}), same?.settled.size]).toEqual([["5"], 3]);
  const renamed = { ...plan, types: plan.types.map((t) => (t.id === "5" ? { ...t, fields: t.fields.map((f, i) => (i === 1 ? { ...f, name: "Sound" } : f)) } : t)) };
  const other = recall(renamed, []);
  expect([Object.keys(other?.fields ?? {}), [...(other?.settled.keys() ?? [])]]).toEqual([[], ["anki:gap-word-1", "anki:gap-word-2"]]);
});

/** A note whose fields hold these. */
const holding = (...held: FieldHeld[]) => ({ given: null, fields: held.map((held) => ({ text: "", picture: null, held })) });

test("a card mended in its file since is held to nothing said of it before", async () => {
  const core = new FakeCore();
  const flow = await choosing(core, "gaps.apkg");
  const back = { path: BONES.path, card: "anki:gap-back" };
  await flow.choose((c) => settleOne(c, back, { type: "1", why: "emptyBack" }, "out", holding("words", "nothing")));
  await importing(flow);
  // The file as it was: still left out.
  const again = await choosing(core, "gaps.apkg");
  const standing = async (of: ImportFlow) => (await of.cards(BONES.path, 0, 50)).find((c) => c.key === back.card);
  expect((await standing(again))?.included).toBe(false);
  core.mendCard(back.card, 1, "An answer since");
  const mended = await choosing(core, "gaps.apkg");
  expect(await standing(mended)).toMatchObject({ included: true, check: null });
  // Nor once something else is chosen, and taken back.
  await mended.choose((c) => ({ ...c, fields: { "1": ["front", "out"] } }));
  expect((await standing(mended))?.check?.stands).toBe("left");
  await mended.choose((c) => ({ ...c, fields: {} }));
  expect(await standing(mended)).toMatchObject({ included: true, check: null });
});

test("a card mended where its type's back was chosen comes in with it, though left before it was planned", async () => {
  const core = new FakeCore();
  const flow = await choosing(core, "gaps.apkg");
  // The last of the words has no meaning.
  const word = { path: BONES.path, card: "anki:gap-word-11" };
  await flow.choose((c) => ({ ...c, fields: { "5": ["front", "out", "back", "tags"] } }));
  const planning = flow.choose((c) => settleOne(c, word, { type: "5", why: "emptyBack" }, "out", holding("words", "words", "nothing", "words")));
  await flow.forget();
  await planning;
  const standing = async () => (await (await choosing(core, "gaps.apkg")).cards(BONES.path, 0, 50)).find((c) => c.key === word.card);
  expect((await standing())?.check?.stands).toBe("left");
  core.mendCard(word.card, 0, "word reworded");
  expect((await standing())?.check?.stands, "still no meaning").toBe("left");
  core.mendCard(word.card, 2, "a meaning since");
  expect((await standing())?.included).toBe(true);
});

test.each([true, false])("a card given its other side has the file's own beside it, if it was mended (%s) since", async (isMended) => {
  const core = new FakeCore();
  const front = { path: BONES.path, card: "anki:gap-front" };
  core.mendCard(front.card, 1, "");
  const give = async (of: ImportFlow, side: "front" | "back", words: string) => {
    const why = side === "front" ? "emptyFront" : "emptyBack";
    const { notes } = await of.notes({ type: "1", within: { lacking: why } }, 0, 50);
    await of.choose((c) => settleOne(c, front, { type: "1", why }, { keep: { [side]: { words } } }, notes.find((n) => n.key === front.card)));
  };
  const flow = await choosing(core, "gaps.apkg");
  await give(flow, "front", "my front");
  await importing(flow);
  if (isMended) core.mendCard(front.card, 0, "file front");
  const again = await choosing(core, "gaps.apkg");
  await give(again, "back", "my back");
  expect(await again.look(front.path, front.card)).toMatchObject({ front: isMended ? "file front" : "my front", back: "my back" });
});

test("a card that lost its front since shows the back it was given while asked for it", async () => {
  const core = new FakeCore();
  const word = { path: BONES.path, card: "anki:gap-word-11" };
  const flow = await choosing(core, "gaps.apkg");
  await flow.choose((c) => settleOne(c, word, { type: "5", why: "emptyBack" }, { keep: { back: { words: "mine" } } }, holding("words", "words", "nothing", "words")));
  await importing(flow);
  core.mendCard(word.card, 0, "");
  core.mendCard(word.card, 1, "{{c1::wurd}}");
  const { notes } = await (await choosing(core, "gaps.apkg")).notes({ type: "5", within: { lacking: "emptyFront" } }, 0, 50);
  expect(notes).toMatchObject([{ key: word.card, given: { back: { words: "mine" } } }]);
});

test("cards asked about again and then left out with the others come in once mended", async () => {
  const core = new FakeCore();
  const flow = await choosing(core, "gaps.apkg");
  const group = { type: "1", why: "emptyBack" } as const;
  const back = { path: BONES.path, card: "anki:gap-back" };
  const all = () => {
    const plan = flow.plan as ImportPlan;
    return flow.choose((c) => settleAll(c, plan.types.find((t) => t.id === "1"), { ...group, alone: plan.checks.find((g) => g.type === "1" && g.why === "emptyBack")?.alone ?? [] }, "out"));
  };
  await all();
  await flow.choose((c) => askAgain(c, back, group));
  await all();
  await importing(flow);
  core.mendCard(back.card, 1, "An answer since");
  const mended = await choosing(core, "gaps.apkg");
  expect((await mended.cards(BONES.path, 0, 50)).find((c) => c.key === back.card)?.included).toBe(true);
});

test("a card given its front, then left out with the others for its back, is asked about once it has one", async () => {
  const core = new FakeCore();
  const both = { path: BONES.path, card: "anki:gap-front" };
  const group = { type: "1", why: "emptyBack" } as const;
  core.mendCard(both.card, 1, "");
  const flow = await choosing(core, "gaps.apkg");
  await flow.choose((c) => settleOne(c, both, { type: "1", why: "emptyFront" }, { keep: { front: { words: "my front" } } }, holding("nothing", "nothing")));
  const alone = (flow.plan as ImportPlan).checks.find((g) => g.type === "1" && g.why === "emptyBack")?.alone ?? [];
  await flow.choose((c) => settleAll(c, undefined, { ...group, alone }, "out"));
  await importing(flow);
  core.mendCard(both.card, 1, "a back since");
  const row = (await (await choosing(core, "gaps.apkg")).cards(BONES.path, 0, 50)).find((c) => c.key === both.card);
  expect(row?.check).toMatchObject({ why: "emptyFront", stands: "asks" });
});

test("the decks ticked since cards were left out are kept with that, and one damaged isn't read", async () => {
  const core = new FakeCore();
  const plan = (await choosing(core, "gaps.apkg")).plan as ImportPlan;
  const out = { type: "5", why: "emptyBack", settle: "out", except: [[...BONES.path]] } as const;
  const left = { ...NONE, groups: [{ ...out, except: [[...BONES.path]] }] };
  remember(plan, left);
  expect(recall(plan, [])?.groups).toEqual([out]);
  remember(plan, { ...NONE, groups: [{ ...out, except: [3] as unknown as string[][] }] });
  expect(recall(plan, [])).toBeNull();
});

test("a choice taken back by hand doesn't come back with the file", async () => {
  const core = new FakeCore();
  const flow = await choosing(core);
  await flow.choose((c) => set(c, BONES, "kind", "typed"));
  await flow.leave();
  const again = await choosing(core);
  await again.choose((c) => ({ ...c, rows: new Map() }));
  await again.leave();
  expect((await choosing(core)).recalled).toBe(false);
});

test("leaving before a choice is planned keeps it, and Start fresh too", async () => {
  const core = new FakeCore();
  const flow = await choosing(core);
  void flow.choose((c) => set(c, BONES, "kind", "typed"));
  await flow.leave();
  const again = await choosing(core);
  expect(setOn(again.choices, BONES).kind).toBe("typed");
  void again.startFresh();
  await again.leave();
  expect((await choosing(core)).recalled).toBe(false);
});

test("choices that couldn't be read back once aren't lost by leaving with none", async () => {
  const core = new FakeCore();
  const flow = await choosing(core);
  await flow.choose((c) => set(c, BONES, "kind", "typed"));
  await flow.leave();
  const real = core.importPlan.bind(core);
  // The first plan made with them fails.
  core.importPlan = (id: ImportId, options: PlanOptions) => {
    if ((options.decks ?? []).length === 0) return real(id, options);
    core.importPlan = real;
    return Promise.reject(new CoreError({ kind: "badInput", message: "no" }));
  };
  const again = await choosing(core);
  expect(again.recalled).toBe(false);
  await again.choose((c) => tick(c, BONES, false));
  await again.choose(() => NONE);
  await again.leave();
  expect((await choosing(core)).recalled).toBe(true);
});
