// SPDX-License-Identifier: AGPL-3.0-or-later
// The web demo's worker: Kata's core in WebAssembly, answering WasmCore's
// requests one at a time, in the order they came.
import load, { call, open, reset } from "kata-web";
import { START_AGAIN, type Reply, type Request } from "./demo-protocol";

const scope = self as unknown as { onmessage: ((event: MessageEvent<Request>) => void) | null; postMessage(reply: Reply): void };

let opened: Promise<unknown> | null = null;
let queue: Promise<void> = Promise.resolve();

async function answer({ id, command, args }: Request): Promise<Reply> {
  try {
    opened ??= load().then(() => open());
    await opened;
    if (command === START_AGAIN) {
      await reset();
      opened = open();
      await opened;
      return { id, ok: null };
    }
    return { id, ok: await call(command, args ?? null) };
  } catch (error) {
    return { id, error: error instanceof Error ? { kind: "failed", message: error.message } : error };
  }
}

scope.onmessage = ({ data }) => {
  queue = queue.then(async () => scope.postMessage(await answer(data)));
};
