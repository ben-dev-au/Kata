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

test("every_line_can_be_reached_a_hundred_at_a_time", async () => {
  const target = document.createElement("div");
  document.body.append(target);
  // Decks that share a name: typing it finds them all, and no fewer.
  const lines = some(230).map((line) => ({ ...line, name: "Week 1" }));
  const app = mount(Ticks, { target, props: { lines, isOn: () => false, ontick: () => undefined, find: "Find a deck" } });
  const drawn = () => target.querySelectorAll("[data-tick]").length;
  const more = () => target.querySelector<HTMLButtonElement>("[data-show-more]");
  expect(drawn()).toBe(100);
  expect(more()?.textContent).toBe("Show 100 more");
  more()?.click();
  flushSync();
  expect(drawn()).toBe(200);
  // The keyboard goes on from the first line just drawn, even once the button goes.
  expect(document.activeElement?.closest("[data-tick]")?.getAttribute("data-tick")).toBe("t100");
  expect(more()?.textContent).toBe("Show 30 more");
  more()?.click();
  flushSync();
  expect(drawn()).toBe(230);
  expect(more()).toBeNull();
  expect(document.activeElement?.closest("[data-tick]")?.getAttribute("data-tick")).toBe("t200");
  // Another search starts from its own first hundred.
  const field = target.querySelector<HTMLInputElement>(".find input");
  if (!field) throw new Error("no find field");
  field.value = "week";
  field.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  expect(drawn()).toBe(100);
  await unmount(app);
  target.remove();
});

test("a_greek_name_is_found_whichever_sigma_is_typed", async () => {
  const target = document.createElement("div");
  document.body.append(target);
  const lines = [...some(20), { id: "greek", name: "ΝΟΣΟΣ" }];
  const app = mount(Ticks, { target, props: { lines, isOn: () => false, ontick: () => undefined, find: "Find a tag" } });
  const field = target.querySelector<HTMLInputElement>(".find input");
  if (!field) throw new Error("no find field");
  for (const typed of ["ΝΟΣ", "νοσος", "νοσοσ"]) {
    field.value = typed;
    field.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    expect([...target.querySelectorAll("[data-tick]")].map((line) => line.getAttribute("data-tick")), typed).toEqual(["greek"]);
  }
  await unmount(app);
  target.remove();
});
