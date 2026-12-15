// SPDX-License-Identifier: AGPL-3.0-or-later
import { describe, expect, it } from "vitest";
import { CoreError, DEMO_CAPABILITIES } from "./api";
import { WasmCore, type Port, type Reply, type Request } from "./wasm";

/** A worker stand-in that answers each request with `answer`. */
function port(answer: (request: Request) => Reply | null): Port & { sent: Request[] } {
  const sent: Request[] = [];
  const self: Port & { sent: Request[] } = {
    sent,
    onmessage: null,
    onerror: null,
    postMessage(request: Request) {
      sent.push(request);
      const reply = answer(request);
      if (reply) queueMicrotask(() => self.onmessage?.({ data: reply }));
    },
  };
  return self;
}

async function failure(promise: Promise<unknown>): Promise<CoreError> {
  try {
    await promise;
  } catch (error) {
    if (error instanceof CoreError) return error;
    throw error;
  }
  throw new Error("expected a CoreError");
}

describe("WasmCore", () => {
  it("has the demo's capabilities", () => {
    expect(new WasmCore(port(() => null), true).capabilities).toEqual(DEMO_CAPABILITIES);
  });

  it("sends each command by name with its arguments, and resolves with the answer", async () => {
    const worker = port((r) => ({ id: r.id, ok: { version: "1.0.0", renderVersion: 1, schemaVersion: 14 } }));
    const core = new WasmCore(worker, true);
    expect(await core.appInfo()).toEqual({ version: "1.0.0", renderVersion: 1, schemaVersion: 14 });
    await core.setDeckLanguage("d1", "rust");
    expect(worker.sent.map(({ command, args }) => ({ command, args }))).toEqual([
      { command: "app_info", args: undefined },
      { command: "set_deck_language", args: { deck: "d1", language: "rust" } },
    ]);
    expect(new Set(worker.sent.map((r) => r.id)).size).toBe(2);
  });

  it("answers each call by its own id, whatever order the replies come in", async () => {
    const waiting: Request[] = [];
    const worker = port((r) => (waiting.push(r), null));
    const core = new WasmCore(worker, true);
    const first = core.setDeckLanguage("a", "rust");
    const second = core.appInfo();
    const [a, b] = waiting;
    worker.onmessage?.({ data: { id: b?.id ?? -1, ok: "second" } });
    worker.onmessage?.({ data: { id: a?.id ?? -1, ok: null } });
    expect(await second).toBe("second");
    expect(await first).toBeNull();
  });

  it("turns the core's error into a CoreError", async () => {
    const core = new WasmCore(port((r) => ({ id: r.id, error: { kind: "badId", message: "no such card" } })), true);
    expect((await failure(core.appInfo())).detail.kind).toBe("badId");
  });

  it("refuses raw bytes, which only the apps take (images, clang-format)", async () => {
    const worker = port(() => null);
    const error = await failure(new WasmCore(worker, true).addMedia(new Uint8Array([1, 2])));
    expect(error.detail.kind).toBe("failed");
    expect(worker.sent).toEqual([]);
  });

  it("open in another tab, says the library is locked and sends nothing", async () => {
    const worker = port(() => null);
    const error = await failure(new WasmCore(worker, false).appInfo());
    expect(error.detail).toEqual({ kind: "openFailed", reason: "locked", folder: "" });
    expect(worker.sent).toEqual([]);
  });
});

describe("WasmCore.startAgain", () => {
  it("asks the worker to start again", async () => {
    const worker = port((r) => ({ id: r.id, ok: null }));
    await new WasmCore(worker, true).startAgain();
    expect(worker.sent.map((r) => r.command)).toEqual(["start_again"]);
  });
});

describe("a worker that fails", () => {
  it("fails every call waiting, and every call after, rather than leaving them waiting", async () => {
    const worker = port(() => null);
    const core = new WasmCore(worker, true);
    const waiting = core.appInfo();
    worker.onerror?.({ message: "the worker's code didn't load" });
    expect((await failure(waiting)).detail.kind).toBe("failed");
    expect((await failure(core.decks({ zone: "UTC", now: 0 }))).detail.kind).toBe("failed");
  });
});
