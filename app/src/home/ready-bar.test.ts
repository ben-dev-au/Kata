// SPDX-License-Identifier: AGPL-3.0-or-later
// Home's ready bar, mounted in the app: its words for a short day's offer.
import { mount, unmount } from "svelte";
import { expect, test, vi } from "vitest";
import App from "../App.svelte";
import { FakeCore } from "../core/fake";

test("a one-minute offer says minute, not minutes", async () => {
  const core = new FakeCore({ specs: [{ name: "Words", collection: null, cards: 1, due: 0, mastered: 0, reviewedToday: 0 }] });
  await core.setSetting("daily_minutes", "5");
  const target = document.createElement("div");
  const app = mount(App, { target, props: { core } });
  await vi.waitFor(() => expect(target.querySelector("[data-ready-time]")?.textContent).toBe("About 1 minute, from 1 deck"));
  void unmount(app);
});
