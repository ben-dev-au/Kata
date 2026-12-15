// SPDX-License-Identifier: AGPL-3.0-or-later
// How the web demo's worker answers: one request at a time, in the order
// they came. A failed open is tried again on the next request, and an
// answer that can't be sent goes back as a failure, so the worker never
// stops answering.
import { START_AGAIN, type Reply, type Request } from "./demo-protocol";

/** Kata's core for the browser (crates/kata-web), as the worker calls it. */
export interface BrowserCore {
  load(): Promise<unknown>;
  open(): Promise<unknown>;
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
  let opened: Promise<unknown> | null = null;
  let queue: Promise<void> = Promise.resolve();

  function ready(): Promise<unknown> {
    opened ??= core
      .load()
      .then(() => core.open())
      .catch((error: unknown) => {
        opened = null;
        throw error;
      });
    return opened;
  }

  async function answer({ id, command, args }: Request): Promise<Reply> {
    try {
      await ready();
      if (command === START_AGAIN) {
        // The reset closes the library, so it opens again next, even if
        // the reset itself fails.
        opened = null;
        await core.reset();
        await ready();
        return { id, ok: null };
      }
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
