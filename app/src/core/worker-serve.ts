// SPDX-License-Identifier: AGPL-3.0-or-later
// How the web demo's worker answers: one request at a time, in the order
// they came. A failed open is tried again on the next request, starting
// again works on a library that won't open, and an answer that can't be
// sent goes back as a failure, so the worker never stops answering.
import { KEPT, START_AGAIN, type Reply, type Request } from "./demo-protocol";

/** Kata's core for the browser (crates/kata-web), as the worker calls it. */
export interface BrowserCore {
  load(): Promise<unknown>;
  open(): Promise<{ kept: boolean }>;
  reset(): Promise<void>;
  call(command: string, args: unknown): Promise<unknown> | unknown;
}

/** The worker's own scope, or a stand-in in tests. */
export interface Scope {
  onmessage: ((event: { data: Request }) => void) | null;
  postMessage(reply: Reply): void;
}

function failed(error: unknown): unknown {
  return error instanceof Error ? { kind: "failed", message: error.message } : error;
}

export function serve(scope: Scope, core: BrowserCore): void {
  let loaded: Promise<unknown> | null = null;
  let opened: Promise<{ kept: boolean }> | null = null;
  let queue: Promise<void> = Promise.resolve();

  /** The core itself, without opening the library. */
  function load(): Promise<unknown> {
    loaded ??= core.load().catch((error: unknown) => {
      loaded = null;
      throw error;
    });
    return loaded;
  }

  function ready(): Promise<{ kept: boolean }> {
    opened ??= load()
      .then(() => core.open())
      .catch((error: unknown) => {
        opened = null;
        throw error;
      });
    return opened;
  }

  async function answer({ id, command, args }: Request): Promise<Reply> {
    try {
      if (command === KEPT) return { id, ok: (await ready()).kept };
      if (command === START_AGAIN) {
        // Needs only the core, not the library open: a library that won't
        // open is what starting again is for. The reset closes the library,
        // so it opens again next, even if the reset itself fails.
        await load();
        opened = null;
        await core.reset();
        await ready();
        return { id, ok: null };
      }
      await ready();
      return { id, ok: await core.call(command, args ?? null) };
    } catch (error) {
      return { id, error: failed(error) };
    }
  }

  function post(reply: Reply): void {
    try {
      scope.postMessage(reply);
    } catch (error) {
      scope.postMessage({ id: reply.id, error: failed(error) });
    }
  }

  scope.onmessage = ({ data }) => {
    queue = queue.then(async () => post(await answer(data))).catch(() => undefined);
  };
}
