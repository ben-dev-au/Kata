// SPDX-License-Identifier: AGPL-3.0-or-later
// One import's flow against the stand-in core: replies that arrive late or
// out of order, and leaving the screen part way.
import { expect, test, vi } from "vitest";
import { FakeCore } from "../core/fake";
import { CoreError } from "../core/api";
import type { ImportId, ImportPlan, PlanOptions } from "../core/api";
import { EVERYTHING, set, setOn, tick } from "./choices";
import { ImportFlow, POLL_MS } from "./flow.svelte";
import { toggleField } from "./settle";

/** A reply held until the test lets it go. */
function held<T>(): { promise: Promise<T>; resolve: (value: T) => void } {
  let resolve: (value: T) => void = () => undefined;
  const promise = new Promise<T>((r) => (resolve = r));
  return { promise, resolve };
}

const TEXT = "Term,Definition\nhola,hello\nadiós,goodbye\n";

async function planned(core: FakeCore): Promise<ImportFlow> {
  const flow = new ImportFlow(core, () => Promise.resolve());
  await flow.pasteText(TEXT);
  expect(flow.stage).toBe("plan");
  return flow;
}

test("a slower, older plan never replaces a newer one, and each change builds on the last asked for", async () => {
  const core = new FakeCore();
  const flow = await planned(core);
  const real = core.importPlan.bind(core);
  // Hold each reply: let the second through first.
  const order: (() => void)[] = [];
  core.importPlan = (id: ImportId, options: PlanOptions) => {
    const reply = real(id, options);
    return new Promise<ImportPlan>((resolve) => {
      order.push(() => void reply.then(resolve));
    });
  };
  const first = flow.role(0, "back");
  const second = flow.role(1, "front");
  expect(flow.planning).toBe(true);
  // Import waits while a plan is being built.
  await flow.start();
  expect(flow.stage).toBe("plan");
  order[1]?.();
  await second;
  order[0]?.();
  await first;
  expect(flow.planning).toBe(false);
  expect(flow.plan?.columns?.roles).toEqual(["back", "front"]);
  expect(flow.choices.roles).toEqual(["back", "front"]);
  await flow.start();
  expect(flow.stage).toBe("importing");
});

test("Import names the plan shown, so a newer one built since is refused", async () => {
  const core = new FakeCore();
  const flow = await planned(core);
  const start = vi.spyOn(core, "importStart");
  await flow.start();
  expect(start).toHaveBeenCalledWith(expect.any(Number), flow.plan?.version);
});

test("leaving while a file is still being sent lets it go once its id is known", async () => {
  const core = new FakeCore();
  const flow = new ImportFlow(core, () => Promise.resolve());
  const sent = held<ImportId>();
  let sending = false;
  core.importFile = () => {
    sending = true;
    return sent.promise;
  };
  const forget = vi.spyOn(core, "importForget");
  const choosing = flow.chooseFile(new File(["a,b\n"], "words.csv"));
  await vi.waitFor(() => expect(sending).toBe(true));
  await flow.leave();
  const id = core.dropFile("other.csv", "a,b\n");
  void core.importDropped();
  sent.resolve(id);
  await choosing;
  expect(forget).toHaveBeenCalledWith(id);
  await expect(core.importProgress(id)).rejects.toThrow();
});

test("a file dropped while another is being sent doesn't take its place", async () => {
  const core = new FakeCore();
  const flow = new ImportFlow(core, () => Promise.resolve());
  const dropped = held<ImportId | null>();
  core.importDropped = () => dropped.promise;
  const checking = flow.checkDropped();
  await flow.chooseFile(new File([TEXT], "words.csv"));
  const other = core.dropFile("other.csv", TEXT);
  dropped.resolve(other);
  expect(await checking).toBe(false);
  expect(flow.plan?.file).toBe("words.csv");
  await expect(core.importProgress(other)).rejects.toThrow();
});

test("leaving mid-import lets it finish, and the library hears when it does", async () => {
  const core = new FakeCore();
  const written = vi.fn(() => Promise.resolve());
  const flow = new ImportFlow(core, written);
  const rows = Array.from({ length: 450 }, (_, i) => `term ${String(i)},meaning ${String(i)}`).join("\n");
  await flow.pasteText(`Term,Definition\n${rows}\n`);
  core.pauseImportAfter(1);
  await flow.start();
  expect(flow.stage).toBe("importing");
  const stop = vi.spyOn(core, "importStop");
  const forget = vi.spyOn(core, "importForget");
  await flow.leave();
  expect(stop).not.toHaveBeenCalled();
  core.resumeImport();
  await vi.waitFor(() => expect(written).toHaveBeenCalled(), { timeout: 5_000 });
  await vi.waitFor(() => expect(forget).toHaveBeenCalled());
});

test("leaving while Import is still being started lets the import finish, and the library hears", async () => {
  const core = new FakeCore();
  const written = vi.fn(() => Promise.resolve());
  const flow = new ImportFlow(core, written);
  await flow.pasteText(TEXT);
  const real = core.importStart.bind(core);
  const reply = held<undefined>();
  core.importStart = (id: ImportId, version: number) => real(id, version).then(() => reply.promise);
  const forget = vi.spyOn(core, "importForget");
  const starting = flow.start();
  const leaving = flow.leave();
  reply.resolve(undefined);
  await starting;
  await leaving;
  await vi.waitFor(() => expect(written).toHaveBeenCalled(), { timeout: 5_000 });
  await vi.waitFor(() => expect(forget).toHaveBeenCalled());
  // It was let go only once it had finished.
  expect(written.mock.invocationCallOrder[0]).toBeLessThan(forget.mock.invocationCallOrder[0] ?? 0);
});

test("leaving while a start that fails is pending lets the import go", async () => {
  const core = new FakeCore();
  const flow = await planned(core);
  const reply = held<undefined>();
  core.importStart = () => reply.promise.then(() => Promise.reject(new Error("made-up failure")));
  const forget = vi.spyOn(core, "importForget");
  const starting = flow.start();
  const leaving = flow.leave();
  reply.resolve(undefined);
  await starting;
  await leaving;
  expect(forget).toHaveBeenCalled();
});

test("a file that moved since its plan says so, and the screen waits for it again", async () => {
  const core = new FakeCore();
  const flow = await planned(core);
  const moved = "The file has moved or changed since it was read. Drop it again.";
  core.importStart = () => Promise.reject(new CoreError({ kind: "unreadable", message: moved }));
  await flow.start();
  expect(flow.stage).toBe("choose");
  expect(flow.problem).toBe(moved);
});

test("opening Import again while an import carries on shows it, to its end", async () => {
  const core = new FakeCore();
  const written = vi.fn(() => Promise.resolve());
  const flow = new ImportFlow(core, written);
  const rows = Array.from({ length: 450 }, (_, i) => `term ${String(i)},meaning ${String(i)}`).join("\n");
  await flow.pasteText(`Term,Definition\n${rows}\n`);
  core.pauseImportAfter(1);
  await flow.start();
  await flow.leave();
  expect(new ImportFlow(new FakeCore(), written).resume()).toBe(false);
  const again = new ImportFlow(core, written);
  expect(again.resume()).toBe(true);
  expect(again.stage).toBe("importing");
  expect(again.plan?.cards).toBe(450);
  const forget = vi.spyOn(core, "importForget");
  core.resumeImport();
  await vi.waitFor(() => expect(again.stage).toBe("done"), { timeout: 5_000 });
  expect(again.summary?.added).toBe(450);
  // The background follow stood down: the library heard once, and the
  // import stays until this screen lets it go.
  await new Promise((settle) => setTimeout(settle, POLL_MS * 3));
  expect(written).toHaveBeenCalledTimes(1);
  expect(forget).not.toHaveBeenCalled();
  expect(new ImportFlow(core, written).resume()).toBe(false);
});

test("Import refused because the library changed says why and builds the plan again", async () => {
  const core = new FakeCore();
  const flow = await planned(core);
  const stale = "Another import wrote to the library since this plan was made. Check it again, then import.";
  const real = core.importStart.bind(core);
  core.importStart = () => Promise.reject(new CoreError({ kind: "badInput", message: stale }));
  const replan = vi.spyOn(core, "importPlan");
  const before = flow.plan?.version;
  await flow.start();
  expect(flow.stage).toBe("plan");
  expect(flow.problem).toBe(stale);
  expect(replan).toHaveBeenCalled();
  expect(flow.plan?.version).not.toBe(before);
  core.importStart = real;
  await flow.start();
  expect(flow.stage).toBe("importing");
});

test("a file chosen while the last import is still being let go never undoes a newer choice", async () => {
  const core = new FakeCore();
  const flow = await planned(core);
  const forgetting = held<undefined>();
  const real = core.importForget.bind(core);
  core.importForget = (id: ImportId) => forgetting.promise.then(() => real(id));
  const older = flow.pasteText("Term,Definition\nuno,one\n");
  core.importForget = real;
  await flow.pasteText("Term,Definition\ndos,two\ntres,three\n");
  expect(flow.stage).toBe("plan");
  forgetting.resolve(undefined);
  await older;
  expect(flow.stage).toBe("plan");
  expect(flow.plan?.cards).toBe(2);
});

test("upload progress from a file replaced since is not shown", async () => {
  const core = new FakeCore();
  const flow = new ImportFlow(core, () => Promise.resolve());
  const first = held<ImportId>();
  let report: (sent: number) => void = () => undefined;
  core.importFile = (_file: File, progress?: (sent: number) => void) => {
    report = progress ?? report;
    return first.promise;
  };
  const choosing = flow.chooseFile(new File(["a,b\n".repeat(1_000)], "big.csv"));
  await vi.waitFor(() => expect(report.length).toBe(1));
  const stale = report;
  core.importFile = FakeCore.prototype.importFile.bind(core);
  await flow.chooseFile(new File(["a,b\n"], "small.csv"));
  stale(4_000);
  expect(flow.sent).not.toBe(4_000);
  first.resolve(core.dropFile("big.csv", "a,b\n"));
  void core.importDropped();
  await choosing;
});

test("Choose another file while Import is still starting leaves the screen on choosing", async () => {
  const core = new FakeCore();
  const flow = await planned(core);
  const starting = held<undefined>();
  const real = core.importStart.bind(core);
  // The core starts it at once; its answer comes late.
  core.importStart = (id: ImportId, version: number) => {
    const reply = real(id, version);
    return starting.promise.then(() => reply);
  };
  const start = flow.start();
  await flow.restart();
  starting.resolve(undefined);
  await start.catch(() => undefined);
  expect(flow.stage).toBe("choose");
});

test("an import left running is still followed after a progress request fails", async () => {
  const core = new FakeCore();
  const written = vi.fn(() => Promise.resolve());
  const flow = new ImportFlow(core, written);
  const rows = Array.from({ length: 450 }, (_, i) => `term ${String(i)},meaning ${String(i)}`).join("\n");
  await flow.pasteText(`Term,Definition\n${rows}\n`);
  core.pauseImportAfter(1);
  await flow.start();
  const real = core.importProgress.bind(core);
  let failOnce = true;
  core.importProgress = (id: ImportId) => {
    if (failOnce) {
      failOnce = false;
      return Promise.reject(new CoreError({ kind: "failed", message: "busy" }));
    }
    return real(id);
  };
  await flow.leave();
  await new Promise((settle) => setTimeout(settle, POLL_MS * 2));
  core.resumeImport();
  await vi.waitFor(() => expect(written).toHaveBeenCalledTimes(1), { timeout: 5_000 });
});

test("a choice that can't be planned is forgotten, and the next builds on what is shown", async () => {
  const core = new FakeCore();
  const flow = await planned(core);
  const real = core.importPlan.bind(core);
  core.importPlan = () => Promise.reject(new CoreError({ kind: "failed", message: "busy" }));
  await flow.choose((choices) => set(choices, EVERYTHING, "kind", "typed"));
  expect(flow.problem).not.toBe("");
  core.importPlan = real;
  await flow.choose((choices) => set(choices, { path: ["Text"], card: null }, "text", "plain"));
  expect(flow.problem).toBe("");
  expect(setOn(flow.choices, EVERYTHING)).toEqual({});
  expect(setOn(flow.choices, { path: ["Text"], card: null })).toEqual({ text: "plain" });
});

test("a type's fields start from where the plan has them", async () => {
  const core = new FakeCore();
  const flow = new ImportFlow(core, () => Promise.resolve());
  await flow.chooseFile(new File(["made-up"], "made-up.apkg"));
  const type = flow.plan?.types.find((t) => t.name === "Anatomy diagram");
  expect(type?.fields.map((f) => f.side)).toEqual(["front", "back", "out"]);
  if (type === undefined) return;
  await flow.choose((choices) => toggleField(choices, type, 2, "extra"));
  expect(flow.plan?.types.find((t) => t.id === type?.id)?.fields.map((f) => f.side)).toEqual(["front", "back", "extra"]);
});

/** Plans asked for from now wait: each is let through, or refused, by its order. */
function eachHeld(core: FakeCore) {
  const real = core.importPlan.bind(core);
  const waiting: ((well: boolean) => void)[] = [];
  core.importPlan = async (id: ImportId, options: PlanOptions) => {
    const well = await new Promise<boolean>((resolve) => waiting.push(resolve));
    if (!well) throw new CoreError({ kind: "unreadable", message: "No." });
    return real(id, options);
  };
  return (at: number, well: boolean) => waiting[at]?.(well);
}

test("a choice that planned is kept when one made after it can't be, whichever is answered first", async () => {
  for (const failsFirst of [false, true]) {
    const core = new FakeCore();
    const flow = await planned(core);
    const answer = eachHeld(core);
    const one = flow.choose((c) => set(c, EVERYTHING, "kind", "typed"));
    const two = flow.choose((c) => set(c, EVERYTHING, "text", "markdown"));
    if (failsFirst) {
      answer(1, false);
      await two;
      // The other may still change what is shown, so Import waits for it.
      expect(flow.planning).toBe(true);
      answer(0, true);
      await one;
    } else {
      answer(0, true);
      await one;
      expect(setOn(flow.choices, EVERYTHING), "a newer one is asked for").toEqual({});
      answer(1, false);
      await two;
    }
    expect(setOn(flow.choices, EVERYTHING), String(failsFirst)).toEqual({ kind: "typed" });
    expect(flow.plan?.rows[0]?.kind.value).toBe("typed");
    expect(flow.problem).toContain("No.");
    expect(flow.planning).toBe(false);
  }
});

test("a choice still being planned is in the next one made, though one between failed", async () => {
  const core = new FakeCore();
  const flow = await planned(core);
  const answer = eachHeld(core);
  const one = flow.choose((c) => set(c, EVERYTHING, "kind", "typed"));
  const two = flow.choose((c) => set(c, EVERYTHING, "text", "markdown"));
  answer(1, false);
  await two;
  const three = flow.choose((c) => set(c, EVERYTHING, "collection", { name: "Study" }));
  answer(2, true);
  await three;
  answer(0, true);
  await one;
  expect(setOn(flow.choices, EVERYTHING)).toEqual({ kind: "typed", collection: { name: "Study" } });
  expect(flow.planning).toBe(false);
});

test("answers in any order, some of them failures, never lose a choice or bring a failed one back", async () => {
  const kinds = ["kind", "text", "collection"] as const;
  const values = ["typed", "markdown", { name: "Study" }] as const;
  const orders = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]];
  for (const order of orders) {
    for (let well = 0; well < 8; well += 1) {
      const good = (at: number) => ((well >> at) & 1) === 1;
      // Asked again after each number of answers.
      for (let after = 0; after <= 3; after += 1) {
        const core = new FakeCore();
        const flow = await planned(core);
        const answer = eachHeld(core);
        const asks: Promise<boolean>[] = [];
        const ask = (at: number) => asks.push(flow.choose((c) => set(c, EVERYTHING, kinds[at] ?? "kind", values[at] as never)));
        for (const at of [0, 1, 2]) ask(at);
        for (const at of order.slice(0, after)) {
          answer(at, good(at));
          await asks[at];
        }
        const said = `${order.join("")} ${well} ${after}`;
        let sent: Record<string, unknown> = {};
        asks.push(flow.choose((c) => {
          sent = { ...setOn(c, EVERYTHING) };
          return c;
        }));
        const failed = (at: number) => order.slice(0, after).includes(at) && !good(at);
        // Each builds on the one before: the last that hasn't failed holds all before it.
        const last = [2, 1, 0].find((at) => !failed(at));
        expect(Object.keys(sent).sort(), said).toEqual(kinds.slice(0, last === undefined ? 0 : last + 1).sort());
        for (const at of order.slice(after)) answer(at, true);
        answer(3, true);
        await Promise.all(asks);
      }
    }
  }
});

test("a row unticked stays so through a change of columns and back", async () => {
  const flow = new ImportFlow(new FakeCore(), () => Promise.resolve());
  await flow.chooseFile(new File(["Term,Definition,Extra\nrun,go,fast\nrun,go,slow\n"], "words.csv"));
  await flow.role(2, "back");
  const rows = await flow.cards(["words"], 0, 10);
  await flow.choose((c) => tick(c, { path: ["words"], card: rows[1]?.key ?? "" }, false));
  expect(flow.plan?.cards).toBe(1);
  await flow.role(2, "extra");
  await flow.role(2, "back");
  expect(flow.plan?.cards).toBe(1);
});
