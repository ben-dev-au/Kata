// SPDX-License-Identifier: AGPL-3.0-or-later
import { flushSync, mount, unmount } from "svelte";
import { expect, test } from "vitest";
import App from "../App.svelte";
import type { OpenFailure } from "../core/api";
import { FakeCore } from "../core/fake";

const reasons: OpenFailure[] = ["newer", "locked", "damaged", "disk"];

test.each(reasons)("a library that fails as %s shows its own cause and the folder", async (reason) => {
  const target = document.createElement("div");
  const app = mount(App, { target, props: { core: new FakeCore({ failure: reason }) } });
  await expect.poll(() => target.querySelector(`[data-open-error="${reason}"]`)).not.toBeNull();
  flushSync();
  expect(target.querySelector("[data-shell]")).toBeNull();
  expect(target.querySelector("[data-folder]")?.textContent).toContain("au.ben-dev.kata");
  const causes = new Set(
    await Promise.all(
      reasons.map(async (other) => {
        const t = document.createElement("div");
        const a = mount(App, { target: t, props: { core: new FakeCore({ failure: other }) } });
        await expect.poll(() => t.querySelector("[data-cause]")).not.toBeNull();
        const text = t.querySelector("[data-cause]")?.textContent;
        void unmount(a);
        return text;
      }),
    ),
  );
  expect(causes.size).toBe(reasons.length);
  void unmount(app);
});

test("an open library shows the shell", async () => {
  const target = document.createElement("div");
  const app = mount(App, { target, props: { core: new FakeCore() } });
  await new Promise((r) => setTimeout(r, 10));
  expect(target.querySelector("[data-shell]")).not.toBeNull();
  expect(target.querySelector("[data-open-error]")).toBeNull();
  void unmount(app);
});
