// SPDX-License-Identifier: AGPL-3.0-or-later
import { mount, unmount } from "svelte";
import { expect, test } from "vitest";
import App from "./App.svelte";

test("the app mounts and shows its shell", () => {
  const target = document.createElement("div");
  const app = mount(App, { target });
  expect(target.querySelector("[data-shell]")).not.toBeNull();
  void unmount(app);
});
