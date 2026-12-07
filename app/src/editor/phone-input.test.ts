// SPDX-License-Identifier: AGPL-3.0-or-later
// Phone keyboards: no autocorrect, capitals or suggestions inside code,
// and the tool row's place above the keyboard.
import { expect, test } from "vitest";
import { keyboardInset } from "./phone-input";
import { field } from "./test-field";

const attrs = (content: HTMLElement) => ["autocorrect", "autocapitalize", "spellcheck"].map((name) => content.getAttribute(name));

test("code_blocks_turn_off_autocorrect_and_the_rest_keeps_it", async () => {
  const doc = "Intro\n```py\nx = 1\n```";
  const handle = await field(doc);
  const content = handle.view.contentDOM;
  handle.view.dispatch({ selection: { anchor: 2 } });
  expect(attrs(content)).toEqual(["on", "sentences", "true"]);
  handle.view.dispatch({ selection: { anchor: doc.indexOf("x = 1") + 2 } });
  expect(attrs(content)).toEqual(["off", "off", "false"]);
  handle.view.dispatch({ selection: { anchor: 2 } });
  expect(attrs(content)).toEqual(["on", "sentences", "true"]);
});

test("the_keyboard_inset_is_the_layout_below_the_visible_viewport", () => {
  expect(keyboardInset(800, { height: 800, offsetTop: 0 })).toBe(0);
  expect(keyboardInset(800, { height: 460, offsetTop: 0 })).toBe(340);
  // Scrolled while the keyboard is up: the visible part moves down.
  expect(keyboardInset(800, { height: 460, offsetTop: 120 })).toBe(220);
  expect(keyboardInset(800, { height: 900, offsetTop: 0 })).toBe(0);
});

test("the_cursor_hook_hears_moves_and_typing", async () => {
  const heard: number[] = [];
  const handle = await field("abc", { hooks: { cursor: (view) => heard.push(view.state.selection.main.head) } });
  // Placing the cursor and focusing are heard too.
  expect(heard.length).toBeGreaterThan(0);
  heard.length = 0;
  handle.view.dispatch({ selection: { anchor: 1 } });
  handle.view.dispatch(handle.view.state.replaceSelection("x"));
  expect(heard).toEqual([1, 2]);
});
