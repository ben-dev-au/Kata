// SPDX-License-Identifier: AGPL-3.0-or-later
import { mount, unmount } from "svelte";
import { expect, test, vi } from "vitest";
import App from "./App.svelte";
import { FakeCore, SCREENSHOT } from "./core/fake";

test("the app mounts and shows its shell once the library is read", async () => {
  const target = document.createElement("div");
  const app = mount(App, { target });
  await vi.waitFor(() => expect(target.querySelector("[data-shell]")).not.toBeNull());
  void unmount(app);
});

/** A fake core that counts the app's reports of its first paint. */
class CountingCore extends FakeCore {
  painted = 0;

  override launched(): Promise<void> {
    this.painted += 1;
    return Promise.resolve();
  }
}

test.each([
  ["the shell", SCREENSHOT, "[data-shell]"],
  ["the error screen", { ...SCREENSHOT, failure: "locked" as const }, "[data-open-error]"],
])("the first paint of %s is reported once", async (_, options, shown) => {
  const core = new CountingCore(options);
  const target = document.createElement("div");
  const app = mount(App, { target, props: { core } });
  await vi.waitFor(() => expect(target.querySelector(shown)).not.toBeNull());
  await vi.waitFor(() => expect(core.painted).toBe(1));
  await new Promise((done) => setTimeout(done, 50));
  expect(core.painted).toBe(1);
  void unmount(app);
});

test("a library that opens but can't be read shows the error screen", async () => {
  const core = new CountingCore({ ...SCREENSHOT, broken: true });
  const target = document.createElement("div");
  const app = mount(App, { target, props: { core } });
  await vi.waitFor(() => expect(target.querySelector("[data-open-error=unknown]")).not.toBeNull());
  await vi.waitFor(() => expect(core.painted).toBe(1));
  void unmount(app);
});
