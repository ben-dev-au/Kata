// SPDX-License-Identifier: AGPL-3.0-or-later
// The web demo's core: Kata's own core, built for the browser, running in a
// worker (worker.ts). Each command goes as `{ id, command, args }` and its
// answer comes back under the same id. One tab at a time has the library:
// the browser keeps one copy, so a second tab says the demo is open elsewhere.
import { CoreError, DEMO_CAPABILITIES } from "./api";
import { asCoreError, CommandCore, type Send } from "./commands";
import { START_AGAIN, type Reply, type Request } from "./demo-protocol";

export type { Reply, Request } from "./demo-protocol";

/** The worker as WasmCore uses it: a `Worker`, or a stand-in in tests. */
export interface Port {
  postMessage(request: Request): void;
  onmessage: ((event: { data: Reply }) => void) | null;
  /** A worker whose code failed to load or threw outside a request. */
  onerror: ((event: { message?: string }) => void) | null;
}

/** The demo has no files from the device, so nothing goes as raw bytes. */
const NO_BYTES: CoreError = new CoreError({ kind: "failed", message: "The web demo can't keep files." });

/** What a second tab is told: the browser's copy is open in the first. */
const ELSEWHERE: CoreError = new CoreError({ kind: "openFailed", reason: "locked", folder: "" });

function sender(port: Port, mine: boolean): Send {
  let next = 0;
  let broken: CoreError | null = null;
  const waiting = new Map<number, { resolve: (value: unknown) => void; reject: (error: unknown) => void }>();
  // A broken worker answers nothing more: every call waiting, and every
  // call after, fails rather than waits.
  port.onerror = (event) => {
    broken = new CoreError({ kind: "failed", message: event.message ?? "The demo's core stopped." });
    for (const call of waiting.values()) call.reject(broken);
    waiting.clear();
  };
  port.onmessage = ({ data }) => {
    const call = waiting.get(data.id);
    if (!call) return;
    waiting.delete(data.id);
    if ("ok" in data) call.resolve(data.ok);
    else call.reject(asCoreError(data.error));
  };
  return <T>(command: string, args?: Record<string, unknown> | Uint8Array): Promise<T> => {
    if (!mine) return Promise.reject(ELSEWHERE);
    if (broken) return Promise.reject(broken);
    if (args instanceof Uint8Array) return Promise.reject(NO_BYTES);
    const id = next++;
    return new Promise<T>((resolve, reject) => {
      waiting.set(id, { resolve: (value) => resolve(value as T), reject });
      port.postMessage({ id, command, args });
    });
  };
}

export class WasmCore extends CommandCore {
  /** `mine`: whether this tab holds the demo's library. */
  constructor(port: Port, mine: boolean) {
    super(sender(port, mine), DEMO_CAPABILITIES);
  }

  /** Empties the demo's library; the sample decks come back as new. */
  startAgain(): Promise<void> {
    return this.send(START_AGAIN);
  }
}

/** The demo's core in this tab: the library's lock if no other tab holds it, and the worker. */
export async function startWasmCore(): Promise<WasmCore> {
  const mine = await new Promise<boolean>((answered) => {
    // Held for as long as the tab is open; `ifAvailable` answers at once.
    void navigator.locks.request("kata-demo-library", { ifAvailable: true }, (lock) => {
      answered(lock !== null);
      return lock === null ? undefined : new Promise<never>(() => undefined);
    });
  });
  const worker = new Worker(new URL("./worker.ts", import.meta.url), { type: "module" });
  return new WasmCore(worker as unknown as Port, mine);
}
