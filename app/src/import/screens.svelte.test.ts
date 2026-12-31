// SPDX-License-Identifier: AGPL-3.0-or-later
// The plan and summary show whatever a file holds: names given twice, and
// answers moved back from the future.
import { flushSync, mount, tick, unmount } from "svelte";
import { expect, test, vi } from "vitest";
import { FakeCore } from "../core/fake";
import type { ImportId, ImportPlan, ImportSummary, NotKept, PlanOptions } from "../core/api";
import { Checks } from "./checks.svelte";
import { ImportFlow } from "./flow.svelte";
import Plan from "./Plan.svelte";
import Summary from "./Summary.svelte";
import TagMenu from "./TagMenu.svelte";
import type { OpenMenu } from "./menu";
import { setOn } from "./choices";
import { tickDeck } from "./settle";

// A card shown whole asks the shell for its library.
vi.mock("../nav/context", async (real) => ({ ...(await real<typeof import("../nav/context")>()), useApp: () => ({ library: { core: new FakeCore() } }) }));

const TWICE: NotKept[] = [
  { name: "same.png", why: "missing" },
  { name: "same.png", why: "missing" },
];

const SUMMARY: ImportSummary = {
  added: 3,
  updated: 0,
  answers: 12,
  collections: [{ id: "1", name: "Languages", at: 0 }, { id: "2", name: "Rust", at: 1 }],
  // Languages' deck was moved during the import.
  nowIn: [{ id: "3", name: "Uni" }, { id: "2", name: "Rust" }],
  movedFromFuture: 4,
  notKept: TWICE,
  skipped: [
    { why: "repeat", count: 1 },
    { why: "repeat", count: 2 },
  ],
  stoppedAt: null,
  total: 3,
};

test("a plan with a file named twice still shows", async () => {
  const core = new FakeCore();
  const flow = new ImportFlow(core, () => Promise.resolve());
  await flow.pasteText("Term,Definition\nhola,hello\n");
  const shown = flow.plan as ImportPlan;
  const plan: ImportPlan = { ...shown, media: { ...shown.media, notKept: TWICE } };
  const target = document.createElement("div");
  const view = mount(Plan, { target, props: { flow, plan } });
  flushSync();
  expect(target.querySelectorAll("[data-left-out] li").length).toBeGreaterThanOrEqual(2);
  void unmount(view);
});

test("the summary shows names given twice, and answers moved from the future", () => {
  const target = document.createElement("div");
  const opened: string[] = [];
  const view = mount(Summary, { target, props: { summary: SUMMARY, plan: null, onopen: (id: string) => opened.push(id), onagain: () => undefined, ondone: () => undefined } });
  flushSync();
  expect([...target.querySelectorAll("[data-not-kept] li")].map((li) => li.textContent.trim())).toEqual(["Same as one above3", "Missing picture: same.png", "Missing picture: same.png"]);
  expect(target.querySelector("[data-moved-from-future]")?.textContent).toContain("4 answers were dated in the future");
  // Each collection cards went to has a button to open it.
  const open = [...target.querySelectorAll<HTMLButtonElement>("[data-open-collection]")];
  expect(open.map((b) => b.getAttribute("aria-label"))).toEqual(["Open Uni", "Open Rust"]);
  open[1]?.click();
  expect(opened).toEqual(["2"]);
  void unmount(view);
});

/** The plan's screen for `file`, as the app shows it. */
async function shown(file: File, core = new FakeCore()): Promise<{ core: FakeCore; flow: ImportFlow; target: HTMLElement; close: () => void }> {
  const flow = new ImportFlow(core, () => Promise.resolve());
  await flow.chooseFile(file);
  const target = document.createElement("div");
  document.body.append(target);
  const props = {
    flow,
    get plan() {
      return flow.plan as ImportPlan;
    },
  };
  const view = mount(Plan, { target, props });
  flushSync();
  return { core, flow, target, close: () => void unmount(view).then(() => target.remove()) };
}

const deckAt = (target: HTMLElement, path: string) => target.querySelector<HTMLElement>(`[data-row="${path}"]`);

test("a file with a row that can't come in given twice still shows its cards", async () => {
  const { target, close } = await shown(new File(["Term,Definition\nuno,\nuno,\ndos,two\n"], "words.csv"));
  deckAt(target, "words")?.querySelector<HTMLElement>("[data-open-deck]")?.click();
  await vi.waitFor(() => expect(target.querySelectorAll("[data-card-row]")).toHaveLength(2));
  expect(target.querySelector("[data-skipped=repeat]")?.textContent).toMatch(/Same as one above\s*1/u);
  close();
});

test("a file's only deck starts open, and closes when asked", async () => {
  const { target, close } = await shown(new File(["made-up"], "made-up.apkg"));
  const only = deckAt(target, "Made-up anatomy")?.querySelector<HTMLElement>("[data-open-deck]");
  expect(only?.getAttribute("aria-expanded")).toBe("true");
  only?.click();
  flushSync();
  expect(only?.getAttribute("aria-expanded")).toBe("false");
  expect(deckAt(target, "Made-up anatomy/Bones")).toBeNull();
  close();
});

test("a box shows what was pressed while the plan is made again, and goes back if it can't be", async () => {
  const { core, target, close } = await shown(new File(["made-up"], "made-up.apkg"));
  const real = core.importPlan.bind(core);
  let go: (well: boolean) => void = () => undefined;
  core.importPlan = (id: ImportId, options: PlanOptions) =>
    new Promise((resolve, reject) => {
      go = (well) => (well ? void real(id, options).then(resolve) : reject(new Error("no")));
    });
  const box = deckAt(target, "Made-up anatomy/Bones")?.querySelector<HTMLInputElement>("[data-tick-row]");
  box?.click();
  flushSync();
  expect(box?.checked).toBe(false);
  go(false);
  await vi.waitFor(() => expect(box?.checked).toBe(true));
  box?.click();
  flushSync();
  go(true);
  await vi.waitFor(() => expect(target.querySelector("[data-import-go]")?.textContent).toBe("Import 16 cards"));
  expect(box?.checked).toBe(false);
  close();
});

test("a deck whose cards stay as they are can't be set to what they wouldn't take", async () => {
  const { flow, target, close } = await shown(new File(["made-up"], "made-up.apkg"));
  await flow.start();
  await vi.waitFor(() => expect(flow.stage).toBe("done"), { timeout: 5_000 });
  await flow.chooseFile(new File(["made-up"], "made-up.apkg"));
  await flow.again("addNewOnly");
  flushSync();
  const cell = (path: string, column: string) => deckAt(target, path)?.querySelector<HTMLButtonElement>(`[data-cell=${column}]`);
  // The two new cards are in the top deck and Bones; Muscles has none, so no text of its is read.
  expect(["collection", "kind", "tags"].map((c) => cell("Made-up anatomy/Muscles", c)?.disabled)).toEqual([true, true, true]);
  expect(cell("Made-up anatomy/Muscles", "text")).toBeNull();
  expect(["collection", "kind", "text", "tags"].map((c) => cell("Made-up anatomy/Bones", c)?.disabled)).toEqual([false, false, false, false]);
  await flow.again("readAgain");
  flushSync();
  expect(cell("Made-up anatomy/Muscles", "kind")?.disabled).toBe(false);
  expect(cell("Made-up anatomy/Muscles", "collection")?.disabled).toBe(true);
  close();
});

test("a card's box shows the press until its row is read again", async () => {
  const { core, flow, target, close } = await shown(new File(["made-up"], "made-up.apkg"));
  deckAt(target, "Made-up anatomy/Bones")?.querySelector<HTMLElement>("[data-open-deck]")?.click();
  await vi.waitFor(() => expect(target.querySelector("[data-card-row]")).not.toBeNull());
  const real = core.importRows.bind(core);
  let go: () => void = () => undefined;
  core.importRows = async (...asked: Parameters<typeof real>) => {
    await new Promise<void>((resolve) => (go = resolve));
    return real(...asked);
  };
  const box = target.querySelector<HTMLInputElement>("[data-card-row] [data-tick-row]");
  const version = flow.plan?.version;
  box?.click();
  await vi.waitFor(() => expect(flow.plan?.version).not.toBe(version));
  await vi.waitFor(() => expect(flow.planning).toBe(false));
  flushSync();
  expect(box?.checked, "planned, its row not read yet").toBe(false);
  go();
  await new Promise((r) => setTimeout(r, 20));
  flushSync();
  expect(box?.checked).toBe(false);
  close();
});

test("after Show more fails, a later choice leaves the focus where it is", async () => {
  const { core, target, close } = await shown(new File(["made-up"], "large.apkg"));
  deckAt(target, "Made-up anatomy/Bones")?.querySelector<HTMLElement>("[data-open-deck]")?.click();
  await vi.waitFor(() => expect(target.querySelector("[data-more-cards]")).not.toBeNull());
  const real = core.importRows.bind(core);
  core.importRows = () => Promise.reject(new Error("no"));
  target.querySelector<HTMLElement>("[data-more-cards]")?.click();
  await vi.waitFor(() => expect(target.textContent).toContain("couldn't be read"));
  core.importRows = real;
  const box = deckAt(target, "Made-up anatomy")?.querySelector<HTMLInputElement>("[data-tick-row]");
  box?.focus();
  box?.click();
  await vi.waitFor(() => expect(target.querySelectorAll("[data-card-row]").length).toBeGreaterThan(50), { timeout: 5_000 });
  await new Promise((r) => setTimeout(r, 50));
  expect(document.activeElement).toBe(box);
  close();
});

test("Start fresh is not offered while the import runs", async () => {
  localStorage.setItem("kata.import.choices", JSON.stringify([{ file: "words.csv", rows: [{ path: [], card: null, row: { kind: "typed" } }], fields: {} }]));
  const { core, flow, target, close } = await shown(new File(["Term,Definition\nhola,hello\n"], "words.csv"));
  const fresh = () => [...target.querySelectorAll("button")].some((b) => b.textContent === "Start fresh");
  expect(fresh()).toBe(true);
  core.pauseImportAfter(0);
  await flow.start();
  flushSync();
  expect(target.textContent).toContain("Set as you had it last time.");
  expect(fresh()).toBe(false);
  close();
  localStorage.clear();
});

test("bringing deleted cards back shows the press, and goes back if it can't be", async () => {
  const core = new FakeCore();
  const first = new ImportFlow(core, () => Promise.resolve());
  await first.chooseFile(new File(["made-up"], "deleted.apkg"));
  await first.start();
  await vi.waitFor(() => expect(first.stage).toBe("done"), { timeout: 5_000 });
  const { flow, target, close } = await shown(new File(["made-up"], "deleted.apkg"), core);
  const box = target.querySelector<HTMLInputElement>("[data-restore] input") as HTMLInputElement;
  box.click();
  await vi.waitFor(() => expect(flow.choices.restore).toBe(true));
  flushSync();
  const real = core.importPlan.bind(core);
  core.importPlan = () => Promise.reject(new Error("no"));
  box.click();
  flushSync();
  expect(box.checked, "the press, while it's planned").toBe(false);
  await vi.waitFor(() => expect(flow.planning).toBe(false));
  flushSync();
  expect(box.checked, "as the plan still has it").toBe(true);
  core.importPlan = real;
  close();
});

test("a tag's box shows the press until its tags are read again, and goes back if they can't be", async () => {
  const core = new FakeCore();
  const { flow, target, close } = await shown(new File(["made-up"], "made-up.apkg"), core);
  const menu: OpenMenu = { ref: { path: [], card: null }, column: "tags", card: null, name: "Everything", from: target };
  const props = {
    flow,
    menu,
    get plan() {
      return flow.plan as ImportPlan;
    },
  };
  const view = mount(TagMenu, { target, props });
  const box = () => target.querySelector<HTMLInputElement>('[data-tick="muscle"] input') as HTMLInputElement;
  await vi.waitFor(() => expect(box()).not.toBeNull());
  expect(box().checked).toBe(true);
  const plan = core.importPlan.bind(core);
  core.importPlan = () => Promise.reject(new Error("no"));
  box().click();
  await vi.waitFor(() => expect(flow.planning).toBe(false));
  flushSync();
  expect(box().checked, "still brought in").toBe(true);
  core.importPlan = plan;
  const tags = core.importTags.bind(core);
  let answer: () => void = () => undefined;
  const held = new Promise<void>((resolve) => (answer = resolve));
  let read = false;
  core.importTags = async (...of) => {
    await held;
    const found = await tags(...of);
    read = true;
    return found;
  };
  box().click();
  await vi.waitFor(() => expect(flow.planning).toBe(false));
  flushSync();
  expect(box().checked, "until its tags are read").toBe(false);
  answer();
  await vi.waitFor(() => expect(read).toBe(true));
  await tick();
  flushSync();
  expect(setOn(flow.choices, menu.ref).tags).toEqual({ muscle: "out" });
  expect(box().checked).toBe(false);
  void unmount(view);
  close();
});

/** The view of cards to check, with one of them open. */
async function checking() {
  // Not here outside a browser.
  Element.prototype.scrollIntoView = () => undefined;
  const it = await shown(new File(["made-up"], "large gaps.apkg"));
  const press = (at: string) => it.target.querySelector<HTMLElement>(at)?.click();
  press("[data-tab=check]");
  await vi.waitFor(() => expect(it.target.querySelector("[data-check-note]")).not.toBeNull());
  const open = async (key: string) => {
    press(`[data-check-row="anki:gap-${key}"]`);
    await vi.waitFor(() => expect(it.target.querySelector("[data-check-note]")?.getAttribute("data-check-note")).toBe(`anki:gap-${key}`));
  };
  return { ...it, press, open };
}

test("cards to check that can't be read leave the list and a way to try again", async () => {
  const { core, target, press, open, close } = await checking();
  await open("word-1");
  const real = core.importNotes.bind(core);
  core.importNotes = () => Promise.reject(new Error("no"));
  press("[data-check-more]");
  await vi.waitFor(() => expect(target.textContent).toContain("couldn't be read"));
  expect(target.querySelector('[data-check-row="anki:gap-word-1"]')).not.toBeNull();
  expect(target.querySelector("[data-check-list]")).not.toBeNull();
  core.importNotes = real;
  press("[data-read-again]");
  await vi.waitFor(() => expect(target.querySelector('[data-check-row="anki:gap-word-59"]')).not.toBeNull());
  expect(target.textContent).not.toContain("couldn't be read");
  close();
});

test("more asked for while a card is being settled doesn't hold it up", async () => {
  const { target, press, open, close } = await checking();
  await open("word-1");
  press("[data-leave]");
  press("[data-check-more]");
  await vi.waitFor(() => expect(target.querySelector("[data-check-note]")?.getAttribute("data-check-note")).toBe("anki:gap-word-2"));
  await open("word-3");
  flushSync();
  expect(target.querySelector<HTMLButtonElement>("[data-leave]")?.disabled).toBe(false);
  close();
});

test("a card opened while another is being settled stays open", async () => {
  const { core, flow, target, press, open, close } = await checking();
  await open("word-1");
  const real = core.importPlan.bind(core);
  let go: () => void = () => undefined;
  core.importPlan = async (...asked: Parameters<typeof real>) => {
    await new Promise<void>((resolve) => (go = resolve));
    return real(...asked);
  };
  press("[data-leave]");
  await open("word-5");
  go();
  await vi.waitFor(() => expect(flow.planning).toBe(false));
  await vi.waitFor(() => expect(target.querySelector('[data-check-row="anki:gap-word-1"]')?.textContent).toContain("Left out"));
  expect(target.querySelector("[data-check-note]")?.getAttribute("data-check-note")).toBe("anki:gap-word-5");
  close();
});

test("a card settled as the list closes leaves the deck opened since to go on", async () => {
  Element.prototype.scrollIntoView = () => undefined;
  const { core, flow, target, close } = await shown(new File(["made-up"], "split gaps.apkg"));
  const press = (at: string) => target.querySelector<HTMLElement>(at)?.click();
  const muscles = ["Made-up anatomy", "Muscles"];
  const count = '[data-row="Made-up anatomy/Muscles"] [data-check-deck]';
  const at = () => target.querySelector("[data-check-note]")?.getAttribute("data-check-note");
  await flow.choose((c) => tickDeck(c, flow.plan as ImportPlan, muscles, false));
  press("[data-tab=check]");
  await vi.waitFor(() => expect(at()).toBe("anki:gap-back"));
  // Settled with that deck left out, and the next card slow to be found.
  const real = core.importNotes.bind(core);
  const held: (() => void)[] = [];
  core.importNotes = async (...asked: Parameters<typeof real>) => {
    await new Promise<void>((resolve) => held.push(resolve));
    return real(...asked);
  };
  press("[data-leave]");
  await vi.waitFor(() => expect(held.length).toBeGreaterThan(0));
  core.importNotes = real;
  press("[data-tab=decks]");
  await flow.choose((c) => tickDeck(c, flow.plan as ImportPlan, muscles, true));
  flushSync();
  press(count);
  await vi.waitFor(() => expect(at()).toBe("anki:gap-word-1"));
  for (const go of held) go();
  await new Promise((resolve) => setTimeout(resolve, 0));
  press("[data-leave]");
  await vi.waitFor(() => expect(target.querySelector("[data-settled]")).not.toBeNull());
  expect(at(), "the deck's next, before the list's").toBe("anki:gap-word-3");
  close();
});

test("a card overtaken by another choice is still counted as settled", async () => {
  const { core, flow, target, press, open, close } = await checking();
  await open("word-1");
  const real = core.importPlan.bind(core);
  const held: (() => void)[] = [];
  core.importPlan = async (...asked: Parameters<typeof real>) => {
    await new Promise<void>((resolve) => held.push(resolve));
    return real(...asked);
  };
  press("[data-leave-all]");
  await vi.waitFor(() => expect(held).toHaveLength(1));
  void flow.choose((c) => ({ ...c, restore: true }));
  held[0]?.();
  await new Promise((r) => setTimeout(r, 20));
  held[1]?.();
  await vi.waitFor(() => expect(target.querySelector("[data-settled]")?.textContent).toContain("60 cards left out"));
  close();
});

test("another tab opened while a card is being settled has no word of it", async () => {
  const { core, target, press, open, close } = await checking();
  await open("word-1");
  const real = core.importNotes.bind(core);
  let go: () => void = () => undefined;
  const wait = new Promise<void>((resolve) => (go = resolve));
  core.importNotes = async (...asked: Parameters<typeof real>) => {
    await wait;
    return real(...asked);
  };
  const failures: unknown[] = [];
  const onfail = (event: PromiseRejectionEvent) => failures.push(event.reason);
  window.addEventListener("unhandledrejection", onfail);
  press("[data-leave]");
  await new Promise((r) => setTimeout(r, 30));
  press("[data-tab=decks]");
  flushSync();
  go();
  await new Promise((r) => setTimeout(r, 50));
  expect([target.querySelector("[data-settled]"), failures]).toEqual([null, []]);
  window.removeEventListener("unhandledrejection", onfail);
  close();
});

test("what is said once all are settled is what became of them", async () => {
  Element.prototype.scrollIntoView = () => undefined;
  const { flow, target, close } = await shown(new File(["made-up"], "two both gaps.apkg"));
  const useReading = async () => {
    target.querySelector<HTMLElement>("[data-tab=check]")?.click();
    await vi.waitFor(() => expect(target.querySelector("[data-check-row='anki:gap-word-0']")).not.toBeNull());
    target.querySelector<HTMLElement>("[data-check-row='anki:gap-word-0']")?.click();
    await vi.waitFor(() => expect(target.querySelector("[data-use='1'] input")).not.toBeNull());
    target.querySelector<HTMLElement>("[data-use='1'] input")?.click();
    await vi.waitFor(() => expect(target.querySelector<HTMLButtonElement>("[data-keep-all]")?.disabled).toBe(false));
    target.querySelector<HTMLElement>("[data-keep-all]")?.click();
    await vi.waitFor(() => expect(target.querySelector("[data-settled]")).not.toBeNull());
    return target.querySelector("[data-settled]")?.textContent;
  };
  // Left out for their back, then given a front: none of them comes in.
  await flow.choose((c) => ({ ...c, groups: [{ type: "5", why: "emptyBack", settle: "out" }], fields: { "5": ["out", "out", "out", "tags"] } }));
  const before = flow.plan?.cards;
  expect(await useReading()).toContain("14 cards given a front");
  expect(flow.plan?.cards).toBe(before);
  // One of them has no meaning, so it waits for its back.
  target.querySelector<HTMLElement>("[data-tab=decks]")?.click();
  await flow.choose((c) => ({ ...c, groups: [], settled: new Map(), fields: { "5": ["out", "out", "back", "tags"] } }));
  expect(await useReading()).toContain("13 cards kept, 1 given a front");
  close();
});

test("cards here already that are given their back are said to be kept", async () => {
  Element.prototype.scrollIntoView = () => undefined;
  const core = new FakeCore();
  const first = new ImportFlow(core, () => Promise.resolve());
  await first.chooseFile(new File(["made-up"], "gaps.apkg"));
  await first.choose((c) => ({ ...c, fields: { "5": ["front", "out", "back", "tags"] } }));
  await first.start();
  await vi.waitFor(() => expect(first.stage).toBe("done"), { timeout: 5_000 });
  const again = await shown(new File(["made-up"], "gaps.apkg"), core);
  await again.flow.startFresh();
  await again.flow.again("readAgain");
  again.target.querySelector<HTMLElement>("[data-tab=check]")?.click();
  await vi.waitFor(() => expect(again.target.querySelector("[data-check-row='anki:gap-word-0']")).not.toBeNull());
  again.target.querySelector<HTMLElement>("[data-check-row='anki:gap-word-0']")?.click();
  await vi.waitFor(() => expect(again.target.querySelector("[data-use='2'] input")).not.toBeNull());
  again.target.querySelector<HTMLElement>("[data-use='2'] input")?.click();
  await vi.waitFor(() => expect(again.target.querySelector<HTMLButtonElement>("[data-keep-all]")?.disabled).toBe(false));
  again.target.querySelector<HTMLElement>("[data-keep-all]")?.click();
  await vi.waitFor(() => expect(again.target.querySelector("[data-settled]")?.textContent).toContain("11 cards kept"));
  again.close();
});

test("a card waiting for its back shows the front it was really given", async () => {
  Element.prototype.scrollIntoView = () => undefined;
  const { flow, target, close } = await shown(new File(["made-up"], "both gaps.apkg"));
  const group = { type: "5", why: "emptyFront" } as const;
  // Level holds nothing for it, so its front is its meaning.
  await flow.choose((c) => ({ ...c, groups: [{ ...group, settle: { keep: { front: { field: 3 } } } }, { ...group, settle: { keep: { front: { field: 2 } } } }] }));
  target.querySelector<HTMLElement>("[data-tab=check]")?.click();
  await vi.waitFor(() => expect(target.querySelector("[data-check-more]")).not.toBeNull());
  target.querySelector<HTMLElement>("[data-check-more]")?.click();
  await vi.waitFor(() => expect(target.querySelector('[data-check-row="anki:gap-both"]')).not.toBeNull());
  target.querySelector<HTMLElement>('[data-check-row="anki:gap-both"]')?.click();
  await vi.waitFor(() => expect(target.querySelector("[data-check-note]")?.getAttribute("data-check-note")).toBe("anki:gap-both"));
  expect(target.querySelector(".half")?.textContent).toContain("made-up meaning");
  expect([...target.querySelectorAll("[data-use]")].map((it) => it.getAttribute("data-use"))).toEqual(["1"]);
  close();
});

test("a field given another place since it was picked is picked no more", async () => {
  const { flow, target, press, open, close } = await checking();
  await open("word-1");
  press("[data-use='2'] input");
  await vi.waitFor(() => expect(target.querySelector<HTMLButtonElement>("[data-keep]")?.disabled).toBe(false));
  press("[data-tab=types]");
  flushSync();
  await flow.choose((c) => ({ ...c, fields: { ...c.fields, "5": ["front", "out", "tags", "tags"] } }));
  press("[data-tab=check]");
  await vi.waitFor(() => expect(target.querySelector("[data-use='1']")).not.toBeNull());
  expect(target.querySelector("[data-use='2']")).toBeNull();
  expect(target.querySelector<HTMLButtonElement>("[data-keep]")?.disabled).toBe(true);
  expect(target.querySelector("[data-keep-all]")?.textContent).toBe("Keep");
  close();
});

test("a card left out that is far down doesn't hide the one still to settle", async () => {
  const { flow, close } = await shown(new File(["made-up"], "huge gaps.apkg"));
  const path = ["Made-up anatomy", "Bones"];
  const group = { type: "5", why: "emptyBack" } as const;
  await flow.choose((c) => ({ ...c, groups: [{ ...group, settle: "out" }], settled: new Map([["anki:gap-word-150", { ...group, path, settle: "asked" }]]) }));
  const read = async (key: string) => {
    const checks = new Checks(flow);
    await checks.read(flow.plan as ImportPlan, { key: `anki:gap-word-${key}`, path, group });
    const list = checks.lists?.find((l) => l.group.type === "5");
    if (list === undefined) throw new Error("no list");
    const keys = [...list.notes, ...list.beyond].map((note) => note.key);
    expect(new Set(keys).size, "none twice").toBe(keys.length);
    expect(checks.rest(list).hidden).toBe(300 - keys.length);
    return ["150", key].map((k) => keys.indexOf(`anki:gap-word-${k}`));
  };
  // Whether the one looked at is after it, before it, near the top or among the same few.
  for (const key of ["250", "120", "20", "152", "148"]) {
    const [asking = -1, looked = -1] = await read(key);
    expect(Math.min(asking, looked), key).toBeGreaterThanOrEqual(0);
    expect(asking < looked, `${key} in the file's order`).toBe(Number(key) > 150);
  }
  close();
});

test("what was settled can still be undone when the plan couldn't be made again", async () => {
  const { core, target, press, open, close } = await checking();
  await open("word-1");
  press("[data-leave]");
  await vi.waitFor(() => expect(target.querySelector("[data-settled] [data-undo]")).not.toBeNull());
  const real = core.importPlan.bind(core);
  core.importPlan = () => Promise.reject(new Error("no"));
  press("[data-settled] [data-undo]");
  await vi.waitFor(() => expect(target.querySelector("[data-plan-problem]")).not.toBeNull());
  await vi.waitFor(() => expect(target.querySelector("[data-settled]")?.textContent).toContain("left out"));
  core.importPlan = real;
  press("[data-settled] [data-undo]");
  await vi.waitFor(() => expect(target.querySelector('[data-check-row="anki:gap-word-1"]')?.textContent).not.toContain("Left out"));
  close();
});

test("a card open to check gives way to the import's progress", async () => {
  const { flow, target, open, close } = await checking();
  await open("word-1");
  const plan = target.querySelector(".plan");
  expect(plan?.classList.contains("opened")).toBe(true);
  flow.stage = "importing";
  flushSync();
  expect(plan?.classList.contains("opened")).toBe(false);
  close();
});

test("trying a failed read again in To check goes to the card once read, and only then", async () => {
  Element.prototype.scrollIntoView = () => undefined;
  const { core, flow, target, close } = await shown(new File(["made-up"], "gaps.apkg"));
  const notes = core.importNotes.bind(core);
  const button = () => target.querySelector<HTMLElement>("[data-read-again]");
  const tab = target.querySelector<HTMLElement>("[data-tab=check]");
  core.importNotes = () => Promise.reject(new Error("no"));
  tab?.click();
  await vi.waitFor(() => expect(button()).not.toBeNull());
  const alert = target.querySelector("[role=alert]");
  button()?.click();
  await vi.waitFor(() => expect(target.querySelector("[role=alert]")).not.toBe(alert));
  await tick();
  // Failed again, then read for another reason: the focus stays.
  core.importNotes = notes;
  tab?.focus();
  await flow.choose((c) => ({ ...c, types: { "2": { out: true } } }));
  await vi.waitFor(() => expect(target.querySelector("[data-check-note]")).not.toBeNull());
  expect(document.activeElement).toBe(tab);
  core.importNotes = () => Promise.reject(new Error("no"));
  await flow.choose((c) => ({ ...c, types: {} }));
  await vi.waitFor(() => expect(button()).not.toBeNull());
  core.importNotes = notes;
  button()?.focus();
  button()?.click();
  await vi.waitFor(() => expect(document.activeElement).toBe(target.querySelector("[data-section=check-card] h3")));
  close();
});

test("a card opened in the table that couldn't be read goes to its heading once it is", async () => {
  const { core, target, close } = await shown(new File(["Term,Definition\nuno,one\n"], "words.csv"));
  const look = core.importCard.bind(core);
  core.importCard = () => Promise.reject(new Error("no"));
  deckAt(target, "words")?.querySelector<HTMLElement>("[data-open-deck]")?.click();
  await vi.waitFor(() => expect(target.querySelector("[data-look]")).not.toBeNull());
  target.querySelector<HTMLElement>("[data-look]")?.click();
  await vi.waitFor(() => expect(target.querySelector("[data-card-look] [data-read-again]")).not.toBeNull());
  core.importCard = look;
  target.querySelector<HTMLElement>("[data-card-look] [data-read-again]")?.focus();
  target.querySelector<HTMLElement>("[data-card-look] [data-read-again]")?.click();
  await vi.waitFor(() => expect(target.querySelector("[data-card-look] [data-card-face]")).not.toBeNull());
  await vi.waitFor(() => expect(document.activeElement).toBe(target.querySelector("[data-look-title]")));
  close();
});

test("a row kept that makes a later one its repeat is still said to be kept", async () => {
  Element.prototype.scrollIntoView = () => undefined;
  const { flow, target, close } = await shown(new File(["uno\t\tn1\ndos\t\tn3\nuno\tn1\tz\n"], "words.tsv"));
  await flow.choose((c) => ({ ...c, roles: ["front", "back", "skip"] }));
  target.querySelector<HTMLElement>("[data-tab=check]")?.click();
  await vi.waitFor(() => expect(target.querySelector("[data-use='2'] input")).not.toBeNull());
  target.querySelector<HTMLElement>("[data-use='2'] input")?.click();
  await vi.waitFor(() => expect(target.querySelector<HTMLButtonElement>("[data-keep-all]")?.disabled).toBe(false));
  target.querySelector<HTMLElement>("[data-keep-all]")?.click();
  await vi.waitFor(() => expect(target.querySelector("[data-settled]")?.textContent).toContain("2 cards kept"));
  expect(target.querySelector("[data-settled]")?.textContent).not.toContain("given");
  close();
});

test("a preview that can't be read says so, and can be tried again", async () => {
  const { core, target, close } = await shown(new File(["made-up"], "gaps.apkg"));
  const preview = () => target.querySelector("[data-section=preview]");
  const [notes, look] = [core.importNotes.bind(core), core.importCard.bind(core)];
  core.importNotes = () => Promise.reject(new Error("no"));
  target.querySelector<HTMLElement>("[data-tab=types]")?.click();
  await vi.waitFor(() => expect(preview()?.textContent).toContain("This card couldn't be read."));
  const first = preview()?.querySelector<HTMLElement>("[data-read-again]");
  const told = preview()?.querySelector("[role=alert]");
  first?.click();
  await vi.waitFor(() => expect(preview()?.querySelector("[role=alert]")).not.toBe(told));
  expect(preview()?.querySelector("[data-read-again]"), "the button stays").toBe(first);
  core.importNotes = notes;
  core.importCard = () => Promise.reject(new Error("no"));
  // Found now, and still not to be shown: it isn't said that it can't come in.
  preview()?.querySelector<HTMLElement>("[data-read-again]")?.click();
  await vi.waitFor(() => expect(preview()?.querySelector("[data-card-unread]")).not.toBeNull());
  expect(preview()?.textContent).not.toContain("can't come in");
  // Failing again, it is said again, with the button still under the finger.
  const button = preview()?.querySelector<HTMLElement>("[data-read-again]");
  const alert = preview()?.querySelector("[role=alert]");
  button?.focus();
  button?.click();
  await vi.waitFor(() => expect(preview()?.querySelector("[role=alert]")).not.toBe(alert));
  expect(document.activeElement).toBe(button);
  core.importCard = look;
  button?.click();
  await vi.waitFor(() => expect(preview()?.querySelector("[data-card-face]")).not.toBeNull());
  expect(document.activeElement, "the button is gone").toBe(preview()?.querySelector("h3"));
  expect(preview()?.textContent).not.toContain("couldn't be read");
  close();
});
