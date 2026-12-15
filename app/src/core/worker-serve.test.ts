// SPDX-License-Identifier: AGPL-3.0-or-later
import { describe, expect, it } from "vitest";
import { KEPT, START_AGAIN, type Reply, type Request } from "./demo-protocol";
import { serve, type BrowserCore, type Scope } from "./worker-serve";

/** A worker's scope stand-in: what it posts, and a way to send it a request. */
function scope(post: (reply: Reply) => void = () => undefined): Scope & { posted: Reply[]; send(request: Request): void } {
  const posted: Reply[] = [];
  const self: Scope & { posted: Reply[]; send(request: Request): void } = {
    posted,
    onmessage: null,
    postMessage(reply) {
      post(reply);
      posted.push(reply);
    },
    send(request) {
      self.onmessage?.({ data: request });
    },
  };
  return self;
}

/** Waits until `n` replies are posted. */
async function replies(self: { posted: Reply[] }, n: number): Promise<Reply[]> {
  for (let i = 0; i < 100 && self.posted.length < n; i++) await new Promise((r) => setTimeout(r, 0));
  return self.posted;
}

function core(over: Partial<BrowserCore> = {}): BrowserCore {
  return { load: async () => undefined, open: async () => ({ kept: true }), reset: async () => undefined, call: async (command) => command, ...over };
}

describe("serve", () => {
  it("says whether the library is kept, as opening found", async () => {
    for (const kept of [true, false]) {
      const self = scope();
      serve(self, core({ open: async () => ({ kept }) }));
      self.send({ id: 1, command: KEPT, args: undefined });
      expect(await replies(self, 1)).toEqual([{ id: 1, ok: kept }]);
    }
  });

  it("starts again even when the stored library won't open, so it can be cleared", async () => {
    let cleared = false;
    let resets = 0;
    const self = scope();
    serve(
      self,
      core({
        open: async () => {
          if (!cleared) throw new Error("the stored library can't be opened");
          return { kept: true };
        },
        reset: async () => {
          resets += 1;
          cleared = true;
        },
      }),
    );
    self.send({ id: 1, command: START_AGAIN, args: undefined });
    expect(await replies(self, 1)).toEqual([{ id: 1, ok: null }]);
    expect(resets).toBe(1);
  });

  it("answers in the order asked", async () => {
    const self = scope();
    serve(self, core());
    self.send({ id: 1, command: "decks", args: undefined });
    self.send({ id: 2, command: "today", args: undefined });
    expect(await replies(self, 2)).toEqual([
      { id: 1, ok: "decks" },
      { id: 2, ok: "today" },
    ]);
  });

  it("opens again after a failed open, rather than failing every call after", async () => {
    let tries = 0;
    const self = scope();
    serve(self, core({ open: async () => (tries++ === 0 ? Promise.reject(new Error("storage busy")) : { kept: true }) }));
    self.send({ id: 1, command: "decks", args: undefined });
    self.send({ id: 2, command: "decks", args: undefined });
    const [first, second] = await replies(self, 2);
    expect(first).toEqual({ id: 1, error: { kind: "failed", message: "storage busy" } });
    expect(second).toEqual({ id: 2, ok: "decks" });
  });

  it("opens again after starting again failed, rather than answering from the emptied library", async () => {
    let resets = 0;
    let opens = 0;
    const self = scope();
    serve(
      self,
      core({
        open: async () => ({ kept: true, n: ++opens }),
        reset: async () => (resets++ === 0 ? Promise.reject(new Error("storage busy")) : undefined),
        call: async () => opens,
      }),
    );
    self.send({ id: 1, command: "decks", args: undefined });
    self.send({ id: 2, command: "start_again", args: undefined });
    self.send({ id: 3, command: "decks", args: undefined });
    const answered = await replies(self, 3);
    expect(answered[1]).toEqual({ id: 2, error: { kind: "failed", message: "storage busy" } });
    // The library was closed for the reset: the next call opens it again.
    expect(answered[2]).toEqual({ id: 3, ok: 2 });
  });

  it("starts again with a library that won't open, since that's what starting again is for", async () => {
    let reset = false;
    const self = scope();
    serve(
      self,
      core({
        open: async () => (reset ? { kept: true } : Promise.reject(new Error("the stored library is damaged"))),
        reset: async () => {
          reset = true;
        },
      }),
    );
    self.send({ id: 1, command: "decks", args: undefined });
    self.send({ id: 2, command: "start_again", args: undefined });
    self.send({ id: 3, command: "decks", args: undefined });
    const answered = await replies(self, 3);
    expect(answered[0]).toEqual({ id: 1, error: { kind: "failed", message: "the stored library is damaged" } });
    expect(answered[1]).toEqual({ id: 2, ok: null });
    expect(answered[2]).toEqual({ id: 3, ok: "decks" });
  });

  it("answers an answer it can't send as a failure, and goes on answering", async () => {
    let posts = 0;
    const self = scope((reply) => {
      if (posts++ === 0 && "ok" in reply) throw new Error("could not be cloned");
    });
    serve(self, core());
    self.send({ id: 1, command: "decks", args: undefined });
    self.send({ id: 2, command: "today", args: undefined });
    expect(await replies(self, 2)).toEqual([
      { id: 1, error: { kind: "failed", message: "could not be cloned" } },
      { id: 2, ok: "today" },
    ]);
  });
});
