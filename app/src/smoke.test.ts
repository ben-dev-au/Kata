// SPDX-License-Identifier: AGPL-3.0-or-later
import { mount, unmount } from "svelte";
import { expect, test, vi } from "vitest";
import App from "./App.svelte";

test("the app mounts and shows its shell once the library is read", async () => {
  const target = document.createElement("div");
  const app = mount(App, { target });
  await vi.waitFor(() => expect(target.querySelector("[data-shell]")).not.toBeNull());
  void unmount(app);
});
