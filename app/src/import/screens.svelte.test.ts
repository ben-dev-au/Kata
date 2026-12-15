// SPDX-License-Identifier: AGPL-3.0-or-later
// The plan and summary show whatever a file holds: names given twice, and
// answers moved back from the future.
import { flushSync, mount, unmount } from "svelte";
import { expect, test } from "vitest";
import { FakeCore } from "../core/fake";
import type { ImportPlan, ImportSummary, NotKept } from "../core/api";
import { ImportFlow } from "./flow.svelte";
import Plan from "./Plan.svelte";
import Summary from "./Summary.svelte";

const TWICE: NotKept[] = [
  { name: "same.png", why: "missing" },
  { name: "same.png", why: "missing" },
];

const SUMMARY: ImportSummary = {
  added: 3,
  updated: 0,
  answers: 12,
  movedFromFuture: 4,
  notKept: TWICE,
  skipped: [
    { why: "repeat", count: 1 },
    { why: "repeat", count: 2 },
  ],
  stoppedAt: null,
  total: 3,
};

test("a plan with a note type and a file named twice still shows", async () => {
  const core = new FakeCore();
  const flow = new ImportFlow(core, () => Promise.resolve());
  await flow.pasteText("Term,Definition\nhola,hello\n");
  const shown = flow.plan as ImportPlan;
  const type = { name: "Basic", kind: "basic" as const, stock: false, styled: true, notes: 1, fields: [] };
  const plan: ImportPlan = { ...shown, types: [type, { ...type }], media: { ...shown.media, notKept: TWICE } };
  const target = document.createElement("div");
  const view = mount(Plan, { target, props: { flow, plan } });
  flushSync();
  expect(target.querySelectorAll("code").length).toBeGreaterThanOrEqual(2);
  void unmount(view);
});

test("the summary shows names given twice, and answers moved from the future", () => {
  const target = document.createElement("div");
  const view = mount(Summary, { target, props: { summary: SUMMARY, plan: null, onagain: () => undefined, ondone: () => undefined } });
  flushSync();
  expect(target.querySelectorAll("[data-not-kept] li")).toHaveLength(4);
  expect(target.querySelector("[data-moved-from-future]")?.textContent).toContain("4 answers were dated in the future");
  void unmount(view);
});
