// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test, vi } from "vitest";
import { languageFor } from "./code-blocks";
import { field, type } from "./test-field";

test("the_limit_takes_no_more", async () => {
  const refused = vi.fn();
  const handle = await field("", { limitBytes: 10, onRefused: refused });
  type(handle.view, "aaaaaaaa");
  expect(handle.bytes).toBe(8);
  // Two bytes each: 8 + 2 = 10 fits; one more doesn't.
  type(handle.view, "é");
  expect(handle.bytes).toBe(10);
  type(handle.view, "b");
  expect(handle.text).toBe("aaaaaaaaé");
  expect(refused).toHaveBeenLastCalledWith("limit");
  // A paste that would pass the limit is refused whole.
  handle.view.dispatch({ changes: { from: 0, to: 2 } });
  handle.view.dispatch({ changes: { from: 0, insert: "xyz" }, userEvent: "input.paste" });
  expect(handle.text).toBe("aaaaaaé");
  expect(refused).toHaveBeenCalledTimes(2);
  handle.view.dispatch({ changes: { from: 0, insert: "xy" }, userEvent: "input.paste" });
  expect(handle.text).toBe("xyaaaaaaé");
});

test("a field already past the limit can still be cut down", async () => {
  const handle = await field("x".repeat(20), { limitBytes: 10 });
  expect(handle.bytes).toBe(20);
  type(handle.view, "y");
  expect(handle.bytes).toBe(20);
  handle.view.dispatch({ changes: { from: 0, to: 5 } });
  expect(handle.bytes).toBe(15);
});

test("each change reaches the owner, and a one-line field stays one line", async () => {
  const changes: string[] = [];
  const handle = await field("a", { single: true, onChange: (text) => changes.push(text) });
  type(handle.view, "b");
  handle.view.dispatch({ changes: { from: 0, insert: "x\ny" } });
  expect(changes).toEqual(["ab"]);
});

test("a field can be read only", async () => {
  const handle = await field("a");
  handle.setEditable(false);
  expect(handle.view.contentDOM.getAttribute("contenteditable")).toBe("false");
  handle.setEditable(true);
  expect(handle.view.contentDOM.getAttribute("contenteditable")).toBe("true");
});

test("invisible characters stay as typed and show as marks", async () => {
  const doc = "a\u200bb\u202ec\u00a0d";
  const handle = await field(doc);
  expect(handle.text).toBe(doc);
  expect(handle.view.contentDOM.querySelectorAll(".cm-specialChar").length).toBeGreaterThanOrEqual(2);
});

test("every direction mark shows, so text can't hide a different order", async () => {
  // Embeddings, overrides and isolates, and the marks that close them.
  const marks = ["\u202a", "\u202b", "\u202c", "\u202d", "\u202e", "\u2066", "\u2067", "\u2068", "\u2069"];
  const handle = await field(marks.map((m) => `x${m}y`).join(" "));
  expect(handle.view.contentDOM.querySelectorAll(".cm-specialChar").length).toBe(marks.length);
});

test("code takes the colours a card's code takes in review", async () => {
  await languageFor("python")?.load();
  const handle = await field("```python\ndef f(): return 'x'  # note\n```\nnext");
  const classes = (word: string) => [...handle.view.contentDOM.querySelectorAll("span")].filter((s) => s.textContent === word).map((s) => s.className);
  expect(classes("def")).toContain("tok-keyword");
  expect(classes("'x'")).toContain("tok-string");
  expect(classes("# note")).toContain("tok-comment");
});

test("a_2000_line_block_types_within_a_frame", async () => {
  await languageFor("python")?.load();
  const code = Array.from({ length: 2000 }, (_, i) => (i % 10 === 0 ? `    v${String(i)} = {{c${String((i / 10) % 9 + 1)}::f(${String(i)})}}` : `    v${String(i)} = f(${String(i)}) + 1`));
  const maths = Array.from({ length: 50 }, (_, i) => `$x_${String(i)}^2$`).join(" ");
  const doc = `\`\`\`python\ndef big():\n${code.join("\n")}\n\`\`\`\n${maths}`;
  const at = doc.indexOf("v1000 =");
  const handle = await field(doc, {}, at);
  const times: number[] = [];
  for (let i = 0; i < 50; i += 1) {
    const head = handle.view.state.selection.main.head;
    const start = performance.now();
    handle.view.dispatch({ changes: { from: head, insert: "a" }, selection: { anchor: head + 1 }, userEvent: "input.type" });
    times.push(performance.now() - start);
  }
  times.sort((a, b) => a - b);
  const median = times[25] ?? Infinity;
  expect(median).toBeLessThan(16.7);
});

function carrying(type: "paste" | "drop", files: File[], text: string): Event {
  const event = new Event(type, { bubbles: true, cancelable: true });
  const data = { files, types: files.length > 0 ? ["Files"] : ["text/plain"], getData: (kind: string) => (kind === "text/plain" ? text : "") };
  Object.defineProperty(event, type === "paste" ? "clipboardData" : "dataTransfer", { value: data });
  return event;
}

test("an_image_pasted_or_dropped_goes_to_the_files_hook_never_in_as_text", async () => {
  const files = vi.fn(() => true);
  const handle = await field("", { hooks: { files } });
  const png = new File([new Uint8Array([1])], "chart.png", { type: "image/png" });
  const paste = carrying("paste", [png], "chart.png");
  handle.view.contentDOM.dispatchEvent(paste);
  expect(files).toHaveBeenLastCalledWith(handle.view, [png]);
  expect(paste.defaultPrevented).toBe(true);
  const drop = carrying("drop", [png], "");
  handle.view.contentDOM.dispatchEvent(drop);
  expect(files).toHaveBeenCalledTimes(2);
  expect(drop.defaultPrevented).toBe(true);
  expect(handle.text).toBe("");
});

test("text_pastes_as_text_when_no_file_comes_with_it", async () => {
  const files = vi.fn(() => true);
  const handle = await field("", { hooks: { files } });
  handle.view.contentDOM.dispatchEvent(carrying("paste", [], "plain words"));
  expect(files).not.toHaveBeenCalled();
});
