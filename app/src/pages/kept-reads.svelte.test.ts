// SPDX-License-Identifier: AGPL-3.0-or-later
// Archived and Recently deleted show the latest read of their list: a read
// started before a restore that lands after a later one doesn't bring the
// restored row back.
import { onTestFinished, expect, test, vi } from "vitest";
import type { Archived, Deleted } from "../core/api";
import { FakeCore } from "../core/fake";
import { mountApp, type Mounted, reduceMotion } from "../test-app";

reduceMotion();

/** A core whose list reads, once `holding`, each wait to be let through, newest first if asked. */
class HeldLists extends FakeCore {
  holding = false;
  readonly #waiting: (() => void)[] = [];

  async #held<T>(read: Promise<T>): Promise<T> {
    // Read now, answer later: as a read the core had already made.
    const found = await read;
    if (this.holding) await new Promise<void>((go) => this.#waiting.push(go));
    return found;
  }

  override recentlyDeleted(): Promise<Deleted[]> {
    return this.#held(super.recentlyDeleted());
  }

  override archived(): Promise<Archived[]> {
    return this.#held(super.archived());
  }

  get held(): number {
    return this.#waiting.length;
  }

  /** Let the waiting reads through, the last one first. */
  releaseNewestFirst(): void {
    this.holding = false;
    for (const go of this.#waiting.splice(0).reverse()) go();
  }
}

const SPECS = [{ name: "Words", collection: null, cards: 3, due: 0, mastered: 0, reviewedToday: 0 }];

function wordsDeck(core: FakeCore): string {
  const id = core.deckNamed("Words");
  if (id === undefined) throw new Error("no deck Words");
  return id;
}

async function open(core: HeldLists, label: string): Promise<Mounted> {
  const app = await mountApp(core);
  onTestFinished(() => {
    app.close();
    core.releaseNewestFirst();
  });
  app.target.querySelector<HTMLElement>("[data-place=settings]")?.click();
  await vi.waitFor(() => expect(app.top().dataset["page"]).toBe("settings"));
  app.button(app.top(), label).click();
  await vi.waitFor(() => expect(app.top().querySelectorAll("[data-kept-row]")).toHaveLength(1));
  return app;
}

/** Two reads of the list held: one from before `change`, one after. */
async function readAcross(core: HeldLists, change: () => Promise<void>): Promise<void> {
  core.holding = true;
  window.dispatchEvent(new Event("focus"));
  await vi.waitFor(() => expect(core.held).toBe(1));
  await change();
  window.dispatchEvent(new Event("focus"));
  await vi.waitFor(() => expect(core.held).toBe(2));
  core.releaseNewestFirst();
}

test("recently_deleted_keeps_the_latest_read", async () => {
  const core = new HeldLists({ specs: SPECS });
  const deck = wordsDeck(core);
  await core.deleteDecks([deck]);
  const app = await open(core, "Recently deleted");
  await readAcross(core, () => core.restoreDeleted({ kind: "deck", id: deck }));
  await new Promise((go) => setTimeout(go, 50));
  expect(app.top().querySelectorAll("[data-kept-row]")).toHaveLength(0);
});

test("archived_keeps_the_latest_read", async () => {
  const core = new HeldLists({ specs: SPECS });
  const deck = wordsDeck(core);
  await core.setArchived("deck", deck, true);
  const app = await open(core, "Archived");
  await readAcross(core, () => core.setArchived("deck", deck, false));
  await new Promise((go) => setTimeout(go, 50));
  expect(app.top().querySelectorAll("[data-kept-row]")).toHaveLength(0);
});
