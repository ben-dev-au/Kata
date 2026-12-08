// SPDX-License-Identifier: AGPL-3.0-or-later
import { afterEach, expect, test } from "vitest";
import { writeSetting } from "../settings/stored";
import { commands, STYLE_KEY } from "./commands";
import { field } from "./test-field";

afterEach(() => {
  writeSetting(STYLE_KEY, null);
});

async function select(text: string, word: string) {
  const handle = await field(text);
  const from = text.indexOf(word);
  handle.view.dispatch({ selection: { anchor: from, head: from + word.length } });
  return handle;
}

test("bold_uses_the_chosen_marker", async () => {
  const plain = await select("a word here", "word");
  commands.bold(plain.view);
  expect(plain.text).toBe("a **word** here");
  // Again takes it off.
  commands.bold(plain.view);
  expect(plain.text).toBe("a word here");

  writeSetting(STYLE_KEY, JSON.stringify({ bold: "__", italic: "_", bullet: "*" }));
  const chosen = await select("a word here", "word");
  commands.bold(chosen.view);
  expect(chosen.text).toBe("a __word__ here");
  commands.italic(chosen.view);
  expect(chosen.text).toBe("a ___word___ here");
  commands.list(chosen.view);
  expect(chosen.text).toBe("* a ___word___ here");
});

test("a_selection_ending_at_a_line_start_leaves_that_line_alone", async () => {
  // Selecting whole lines (Shift+Down, a triple click) ends at the next line's start.
  const listed = await field("one\ntwo");
  listed.view.dispatch({ selection: { anchor: 0, head: 4 } });
  commands.list(listed.view);
  expect(listed.text).toBe("- one\ntwo");
  const quoted = await field("one\ntwo");
  quoted.view.dispatch({ selection: { anchor: 4, head: 0 } });
  commands.quote(quoted.view);
  expect(quoted.text).toBe("> one\ntwo");
  const fenced = await field("one\ntwo");
  fenced.view.dispatch({ selection: { anchor: 0, head: 4 } });
  commands.codeBlock(fenced.view);
  expect(fenced.text).toBe("```\none\n```\ntwo");
  // An empty selection at a line's start is still that line.
  const here = await field("one\ntwo", {}, 4);
  commands.list(here.view);
  expect(here.text).toBe("one\n- two");
});

test("a style setting that can't be read is the usual one", async () => {
  writeSetting(STYLE_KEY, "{not json");
  const handle = await select("a word", "word");
  commands.bold(handle.view);
  expect(handle.text).toBe("a **word**");
  writeSetting(STYLE_KEY, JSON.stringify({ bold: "<b>" }));
  commands.bold(handle.view);
  commands.bold(handle.view);
  expect(handle.text).toBe("a **word**");
});

test("a_cloze_wraps_the_selection_with_the_next_number", async () => {
  const handle = await select("Paris is in France", "Paris");
  commands.cloze(handle.view, false);
  expect(handle.text).toBe("{{c1::Paris}} is in France");
  const at = handle.text.indexOf("France");
  handle.view.dispatch({ selection: { anchor: at, head: at + "France".length } });
  commands.cloze(handle.view, false);
  expect(handle.text).toBe("{{c1::Paris}} is in {{c2::France}}");
  // With nothing selected, an empty cloze with the cursor inside; the same number when asked.
  handle.view.dispatch({ selection: { anchor: 0 } });
  commands.cloze(handle.view, true);
  expect(handle.text).toBe("{{c2::}}{{c1::Paris}} is in {{c2::France}}");
  expect(handle.view.state.selection.main.head).toBe("{{c2::".length);
});

test("a cloze number can come from the whole card", async () => {
  const handle = await select("Back side", "Back");
  handle.setHooks({ nextCloze: (same) => (same ? 4 : 5) });
  commands.cloze(handle.view, false);
  expect(handle.text).toBe("{{c5::Back}} side");
});
