// SPDX-License-Identifier: AGPL-3.0-or-later
// Re-indenting needs the block's language, which loads on first use: Format
// pressed before it has arrived still re-indents, rather than saying so
// and changing nothing.
import { expect, test } from "vitest";
import { field } from "../test-field";
import { formatBlock } from "./block";

test("a_language_not_yet_loaded_still_re_indents", async () => {
  // Nothing in this file loads HTML first.
  const doc = "```html\n<div>\n<p>a</p>\n</div>\n```";
  const handle = await field(doc, {}, 9);
  expect(await formatBlock(handle.view, 0, 60, {})).toBe("HTML has no formatter here yet. Re-indented instead.");
  expect(handle.text).toBe("```html\n<div>\n  <p>a</p>\n</div>\n```");
});
