// SPDX-License-Identifier: AGPL-3.0-or-later
// Format pressed on a block: formatted, re-indented, or left as it was with
// a note saying why.
import { expect, test } from "vitest";
import { languageFor } from "../code-blocks";
import { field, settle } from "../test-field";
import { formatBlock } from "./block";

test("a_block_is_formatted_and_says_undo_puts_it_back", async () => {
  const doc = "Intro\n```js\nconst   x=1\n```";
  const handle = await field(doc);
  expect(await formatBlock(handle.view, doc.indexOf("```"), 60, {})).toBe("Formatted. Undo puts it back.");
  expect(handle.text).toBe("Intro\n```js\nconst x = 1;\n```");
  expect(await formatBlock(handle.view, doc.indexOf("```"), 60, {})).toBe("Already formatted.");
});

test("no_formatter_re_indents_instead", async () => {
  await languageFor("html")?.load();
  const doc = "```html\n<div>\n<p>a</p>\n</div>\n```";
  const handle = await field(doc, {}, 9);
  await settle();
  expect(await formatBlock(handle.view, 0, 60, {})).toBe("HTML has no formatter here yet. Re-indented instead.");
  expect(handle.text).toBe("```html\n<div>\n  <p>a</p>\n</div>\n```");
});

test("unreadable_code_changes_nothing", async () => {
  const doc = "```js\nconst a = 1;\nconst b = ;\n```";
  const handle = await field(doc);
  expect(await formatBlock(handle.view, 0, 60, {})).toBe("Line 2 can't be read as JavaScript, so nothing changed.");
  expect(handle.text).toBe(doc);
});

test("typing_while_it_formats_keeps_the_typing", async () => {
  const doc = "```rust\nfn main(){}\n```";
  const handle = await field(doc);
  let finish: (code: string) => void = () => undefined;
  const slow = new Promise<string>((resolve) => {
    finish = resolve;
  });
  const formatting = formatBlock(handle.view, 0, 60, { rustfmt: async () => ({ kind: "formatted", code: await slow }) });
  handle.view.dispatch({ changes: { from: doc.indexOf("}") + 1, insert: " // typed" } });
  finish("fn main() {}\n");
  expect(await formatting).toBe("The code changed while it was being formatted, so nothing changed.");
  expect(handle.text).toBe("```rust\nfn main(){} // typed\n```");
});
