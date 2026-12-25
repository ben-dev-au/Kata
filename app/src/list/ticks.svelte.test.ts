// SPDX-License-Identifier: AGPL-3.0-or-later
// A long list of boxes keeps its find field while something is typed in it.
import { flushSync, mount, unmount } from "svelte";
import { expect, test } from "vitest";
import Ticks, { type TickLine } from "./Ticks.svelte";

const some = (count: number): TickLine[] => Array.from({ length: count }, (_, i) => ({ id: `t${String(i)}`, name: `tag ${String(i)}` }));

test("the_find_field_stays_while_it_holds_something", async () => {
  let lines = $state.raw(some(13));
  const target = document.createElement("div");
  const app = mount(Ticks, {
    target,
    props: {
      get lines() {
        return lines;
      },
      isOn: () => false,
      ontick: () => undefined,
      find: "Find a tag",
    },
  });
  const field = () => target.querySelector<HTMLInputElement>(".find input");
  const typed = field();
  if (!typed) throw new Error("no find field");
  typed.value = "tag 3";
  typed.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  expect(target.querySelectorAll("[data-tick]")).toHaveLength(1);
  // One goes from the library meanwhile: what is typed can still be seen and cleared.
  lines = some(12);
  flushSync();
  expect(field()?.value).toBe("tag 3");
  await unmount(app);
});
