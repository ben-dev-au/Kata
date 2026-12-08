// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test, vi } from "vitest";
import { field, press } from "./test-field";

test("esc_leaves_the_field_and_enter_comes_back", async () => {
  const handle = await field("some text");
  handle.view.dispatch({ selection: { anchor: 0, head: 4 } });
  // First Esc only drops the selection.
  expect(press(handle.view, "Escape")).toBe(true);
  expect(handle.view.state.selection.main.empty).toBe(true);
  expect(handle.view.hasFocus).toBe(true);
  // Then it leaves, to the field's outline, out of the way of Tab.
  expect(press(handle.view, "Escape")).toBe(true);
  const outline = handle.view.dom.parentElement;
  expect(document.activeElement).toBe(outline);
  expect(handle.view.contentDOM.tabIndex).toBe(-1);
  outline?.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
  expect(handle.view.hasFocus).toBe(true);
  expect(handle.view.contentDOM.tabIndex).toBe(0);
});

test("leaving the outline makes the field a tab stop again", async () => {
  const handle = await field("text");
  press(handle.view, "Escape");
  const outline = handle.view.dom.parentElement;
  outline?.blur();
  expect(handle.view.contentDOM.tabIndex).toBe(0);
});

test("the shortcuts reach the field's owner", async () => {
  const save = vi.fn(() => true);
  const handle = await field("text", { hooks: { save } });
  expect(press(handle.view, "Mod-Enter")).toBe(true);
  expect(save).toHaveBeenCalledOnce();
  expect(press(handle.view, "Mod-b")).toBe(true);
  expect(handle.text).toBe("text****");
});
