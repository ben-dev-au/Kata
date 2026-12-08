// SPDX-License-Identifier: AGPL-3.0-or-later
// A block's code replaced by a format or re-indented: one step of Undo each.
import { undo } from "@codemirror/commands";
import { expect, test, vi } from "vitest";
import { languageFor } from "../code-blocks";
import { field, press, settle, type } from "../test-field";
import { reindent, replaceCode } from "./apply";

test("undo_after_format_restores_exactly", async () => {
  const doc = "Before\n```js\nconst   x=1\n```\nAfter";
  const handle = await field(doc, {}, doc.indexOf("1") + 1);
  type(handle.view, "2");
  const typed = handle.text;
  expect(replaceCode(handle.view, doc.indexOf("```"), "const x = 12;")).toBe(true);
  expect(handle.text).toBe("Before\n```js\nconst x = 12;\n```\nAfter");
  undo(handle.view);
  expect(handle.text).toBe(typed);
});

test("reindent_uses_the_languages_own_rules", async () => {
  await languageFor("javascript")?.load();
  const doc = "```js\nfunction f() {\nif (a) {\nreturn 1;\n}\n}\n```";
  const handle = await field(doc, {}, 7);
  await settle();
  expect(reindent(handle.view, 0)).toBe(true);
  expect(handle.text).toBe("```js\nfunction f() {\n  if (a) {\n    return 1;\n  }\n}\n```");
  undo(handle.view);
  expect(handle.text).toBe(doc);
});

test("format_is_asked_for_by_the_code_bar_and_shift_alt_f", async () => {
  const format = vi.fn();
  const doc = "Text\n\n```python\nx=1\n```";
  const handle = await field(doc, { hooks: { format } }, doc.indexOf("x="));
  expect(press(handle.view, "Shift-Alt-f")).toBe(true);
  expect(format).toHaveBeenLastCalledWith(handle.view, doc.indexOf("```"));
  // Outside code it is left alone.
  handle.view.dispatch({ selection: { anchor: 1 } });
  expect(press(handle.view, "Shift-Alt-f")).toBe(false);
  const button = handle.view.dom.querySelector<HTMLButtonElement>(".kata-editor-format");
  expect(button?.textContent).toBe("Format");
  button?.click();
  expect(format).toHaveBeenCalledTimes(2);
});
