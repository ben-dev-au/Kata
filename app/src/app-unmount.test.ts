// SPDX-License-Identifier: AGPL-3.0-or-later
// Closing the app while the library is still loading leaves nothing
// running behind it: no day watcher starts once the load finishes.
import { mount, unmount } from "svelte";
import { expect, test, vi } from "vitest";
import App from "./App.svelte";
import type { DeckSummary } from "./core/api";
import { FakeCore, SCREENSHOT } from "./core/fake";

/** A core whose first deck read finishes when the test says. */
class HeldCore extends FakeCore {
  finish: (() => void) | null = null;

  override decks(dayStart: number) {
    return new Promise<DeckSummary[]>((resolve) => {
      this.finish = () => {
        void super.decks(dayStart).then(resolve);
      };
    });
  }
}

test("an_app_closed_while_loading_starts_no_day_watcher", async () => {
  const core = new HeldCore(SCREENSHOT);
  const listen = vi.spyOn(window, "addEventListener");
  const app = mount(App, { target: document.createElement("div"), props: { core } });
  await vi.waitFor(() => {
    expect(core.finish).not.toBeNull();
  });
  await unmount(app);
  core.finish?.();
  await new Promise((resolve) => setTimeout(resolve, 20));
  expect(listen.mock.calls.filter(([type]) => type === "focus")).toEqual([]);
  listen.mockRestore();
});
