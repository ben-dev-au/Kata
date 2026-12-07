// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { field, settle, shown } from "./test-field";

const DOC = "**bold** and `code`\n# Title\nplain [link](https://example.com)";

function lineStart(text: string, n: number): number {
  return text.split("\n").slice(0, n).join("\n").length + (n > 0 ? 1 : 0);
}

test("marks_show_only_on_the_cursors_line", async () => {
  const handle = await field(DOC, {}, lineStart(DOC, 2));
  expect(shown(handle.view)).toEqual(["bold and code", "Title", "plain [link](https://example.com)"]);
  handle.view.dispatch({ selection: { anchor: lineStart(DOC, 0) } });
  expect(shown(handle.view)).toEqual(["**bold** and `code`", "Title", "plain link"]);
  handle.view.dispatch({ selection: { anchor: lineStart(DOC, 1) + 2 } });
  expect(shown(handle.view)).toEqual(["bold and code", "# Title", "plain link"]);
  // A selection over two lines shows both.
  handle.view.dispatch({ selection: { anchor: 0, head: lineStart(DOC, 1) + 2 } });
  expect(shown(handle.view).slice(0, 2)).toEqual(["**bold** and `code`", "# Title"]);
});

test("source mode, or a field not being typed in, shows its marks as they are or not at all", async () => {
  const handle = await field(DOC, {}, 0);
  handle.setLive(false);
  expect(shown(handle.view)).toEqual(DOC.split("\n"));
  handle.setLive(true);
  handle.view.contentDOM.blur();
  await settle();
  expect(shown(handle.view)).toEqual(["bold and code", "Title", "plain link"]);
});

test("clozes_inside_code_stay_clozes", async () => {
  const doc = "```python\nx = {{c1::y}} + {{c2::z}}\n```\nThe {{c1::answer}}";
  const handle = await field(doc, {}, doc.length);
  const lines = shown(handle.view);
  // The fences hide; the code's clozes show as clozes, numbered as there are two.
  expect(lines[1]).toBe("x = y1 + z2");
  const code = handle.view.contentDOM.querySelectorAll(".cm-line")[1];
  expect([...(code?.querySelectorAll(".kata-editor-cloze") ?? [])].map((c) => c.textContent)).toEqual(["y", "z"]);
  // On its own line, a cloze shows its marks.
  expect(lines[3]).toBe("The {{c1::answer}}");
});

test("one cloze number is not shown", async () => {
  const doc = "The {{c1::sun}} and {{c1::moon}}\nnext";
  const handle = await field(doc);
  expect(shown(handle.view)[0]).toBe("The sun and moon");
});

test("maths shows typeset off its line and as typed on it", async () => {
  const doc = "Area $\\pi r^2$ and $$E=mc^2$$\nnext";
  const handle = await field(doc);
  const maths = handle.view.contentDOM.querySelectorAll(".kata-editor-maths");
  expect(maths).toHaveLength(2);
  expect(maths[0]?.querySelector("math")).not.toBeNull();
  // A price is not maths.
  const price = await field("It costs $5 and $6 now\nnext");
  expect(price.view.contentDOM.querySelectorAll(".kata-editor-maths")).toHaveLength(0);
  // The price's field took focus; back to the first, on the maths' line.
  handle.view.dispatch({ selection: { anchor: 3 } });
  handle.focus();
  await settle();
  expect(shown(handle.view)[0]).toBe(doc.split("\n")[0]);
});

test("a code block names its language", async () => {
  const doc = "```rust\nfn main() {}\n```\nnext";
  const handle = await field(doc);
  const bar = handle.view.contentDOM.querySelector(".kata-editor-codebar");
  expect(bar?.textContent).toContain("Rust");
  // Its button is for the mouse; the keyboard has the toolbar.
  expect(bar?.querySelector("button")?.tabIndex).toBe(-1);
});
