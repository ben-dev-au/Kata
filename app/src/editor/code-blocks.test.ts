// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { blockAt, chosenLanguage, LANGUAGE_CHOICES, languageFor, setBlockLanguage } from "./code-blocks";
import { field, press, type } from "./test-field";

test("a block's language is read from its fence", async () => {
  expect(languageFor("Python")?.name).toBe("Python");
  expect(languageFor("py extra words")?.name).toBe("Python");
  expect(languageFor("c++")?.name).toBe("C and C++");
  expect(languageFor("brainfudge")).toBeNull();
  expect(languageFor("")).toBeNull();
  const doc = "```go\nx\n```";
  const handle = await field(doc, {}, 7);
  expect(blockAt(handle.view.state)).toMatchObject({ info: "go", inCode: true });
  handle.view.dispatch({ selection: { anchor: 2 } });
  expect(blockAt(handle.view.state)?.inCode).toBe(false);
});

test("enter_in_code_keeps_the_indent", async () => {
  await languageFor("python")?.load();
  const doc = "```python\ndef f():\n    x = 1\n```";
  const handle = await field(doc, {}, doc.indexOf("1") + 1);
  expect(press(handle.view, "Enter")).toBe(true);
  expect(handle.text).toBe("```python\ndef f():\n    x = 1\n    \n```");
});

test("tab_leaves_the_line_a_selection_ends_before", async () => {
  await languageFor("python")?.load();
  const doc = "```python\na\nb\n```";
  const handle = await field(doc);
  const a = doc.indexOf("a");
  handle.view.dispatch({ selection: { anchor: a + 2, head: a } });
  expect(press(handle.view, "Tab")).toBe(true);
  expect(handle.text).toBe("```python\n    a\nb\n```");
  expect(press(handle.view, "Shift-Tab")).toBe(true);
  expect(handle.text).toBe(doc);
});

test("tab_indents_only_in_code", async () => {
  await languageFor("python")?.load();
  const prose = await field("hello");
  expect(press(prose.view, "Tab")).toBe(false);
  expect(prose.text).toBe("hello");

  const python = await field("```python\n\n```", {}, 10);
  expect(press(python.view, "Tab")).toBe(true);
  expect(python.text).toBe("```python\n    \n```");
  expect(press(python.view, "Shift-Tab")).toBe(true);
  expect(python.text).toBe("```python\n\n```");

  // Go is indented with tabs.
  const go = await field("```go\n\n```", {}, 6);
  press(go.view, "Tab");
  expect(go.text).toBe("```go\n\t\n```");

  // A list item moves in and out.
  const list = await field("- one\n- two", {}, 9);
  expect(press(list.view, "Tab")).toBe(true);
  expect(list.text).toBe("- one\n  - two");
});

test("tab moves on when the field says so", async () => {
  const moved: number[] = [];
  const handle = await field("hello", { hooks: { tab: (_, dir) => (moved.push(dir), true) } });
  press(handle.view, "Tab");
  press(handle.view, "Shift-Tab");
  expect(moved).toEqual([1, -1]);
});

test("brackets_close_in_code_only", async () => {
  await languageFor("python")?.load();
  const prose = await field("say ");
  type(prose.view, "(");
  expect(prose.text).toBe("say (");

  const code = await field("```python\nf\n```", {}, 11);
  type(code.view, "(");
  expect(code.text).toBe("```python\nf()\n```");
});

test("a new code block starts in the deck's language", async () => {
  const handle = await field("", { hooks: { defaultLanguage: () => "rust" } });
  press(handle.view, "Mod-Shift-k");
  expect(handle.text).toBe("```rust\n\n```");
  expect(blockAt(handle.view.state)).toMatchObject({ info: "rust", inCode: true });
});

test("a_blocks_language_can_be_set_or_cleared", async () => {
  const handle = await field("Intro\n```\nlet x = 1;\n```\n", {}, 12);
  const block = blockAt(handle.view.state);
  expect(block?.info).toBe("");
  setBlockLanguage(handle.view, block?.from ?? -1, "rust");
  expect(handle.text).toBe("Intro\n```rust\nlet x = 1;\n```\n");
  setBlockLanguage(handle.view, block?.from ?? -1, "python");
  expect(handle.text).toBe("Intro\n```python\nlet x = 1;\n```\n");
  setBlockLanguage(handle.view, block?.from ?? -1, "");
  expect(handle.text).toBe("Intro\n```\nlet x = 1;\n```\n");
  // Not a block: nothing changes.
  expect(setBlockLanguage(handle.view, 0, "go")).toBe(false);
  expect(handle.text).toBe("Intro\n```\nlet x = 1;\n```\n");
});

test("plain_text_is_one_choice_and_writes_no_language", () => {
  expect(LANGUAGE_CHOICES.filter((c) => c.name === "Plain text")).toEqual([{ id: "", name: "Plain text" }]);
  expect(LANGUAGE_CHOICES.map((c) => c.id)).toContain("rust");
  expect(chosenLanguage("text")).toBe("");
  expect(chosenLanguage("")).toBe("");
  expect(chosenLanguage("unknown")).toBe("");
  expect(chosenLanguage("py")).toBe("python");
});
