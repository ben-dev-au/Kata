// SPDX-License-Identifier: AGPL-3.0-or-later
// Format pressed on a block: formatted, re-indented, or left as it was with
// a note saying why.
import { expect, test } from "vitest";
import { languageFor } from "../code-blocks";
import { field, settle } from "../test-field";
import { formatBlock } from "./block";
import type { Tools } from "./index";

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

/** A formatter that answers when told to, and what it was told. */
function held(): { rustfmt: NonNullable<Tools["rustfmt"]>; finish: (code: string) => void } {
  let finish: (code: string) => void = () => undefined;
  const slow = new Promise<string>((resolve) => {
    finish = resolve;
  });
  return { rustfmt: async () => ({ kind: "formatted", code: await slow }), finish };
}

test("a_change_above_the_block_while_it_formats_doesnt_stop_it", async () => {
  // Such as the block above, formatted a moment before.
  const doc = "```js\nconst   x=1\n```\n```rust\nfn main(){}\n```";
  const handle = await field(doc);
  const { rustfmt, finish } = held();
  const formatting = formatBlock(handle.view, doc.indexOf("```rust"), 60, { rustfmt });
  expect(await formatBlock(handle.view, 0, 60, {})).toBe("Formatted. Undo puts it back.");
  finish("fn main() {}\n");
  expect(await formatting).toBe("Formatted. Undo puts it back.");
  expect(handle.text).toBe("```js\nconst x = 1;\n```\n```rust\nfn main() {}\n```");
});

test("a_block_deleted_while_it_formats_leaves_the_same_code_below_alone", async () => {
  const block = "```rust\nfn main(){}\n```\n";
  const handle = await field(block + block);
  const { rustfmt, finish } = held();
  const formatting = formatBlock(handle.view, 0, 60, { rustfmt });
  handle.view.dispatch({ changes: { from: 0, to: block.length } });
  finish("fn main() {}\n");
  expect(await formatting).toBe("The code changed while it was being formatted, so nothing changed.");
  expect(handle.text).toBe(block);
});
