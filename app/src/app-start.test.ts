// SPDX-License-Identifier: AGPL-3.0-or-later
// A core that can't be loaded (its code missing from a damaged install,
// say) still reaches the error screen, never a blank window.
import { mount, unmount } from "svelte";
import { expect, test, vi } from "vitest";

vi.mock("./core/choose", () => ({
  chooseCore: () => Promise.reject(new Error("the core's code didn't load")),
}));

const { default: App } = await import("./App.svelte");

test("a core that can't be loaded shows the error screen", async () => {
  const target = document.createElement("div");
  const app = mount(App, { target });
  await expect.poll(() => target.querySelector('[data-open-error="unknown"]')).not.toBeNull();
  void unmount(app);
});
