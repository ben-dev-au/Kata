// SPDX-License-Identifier: AGPL-3.0-or-later
// For the editor's tests: a field in the test page, and keys pressed in it.
import { EditorView, runScopeHandlers } from "@codemirror/view";
import { afterEach } from "vitest";
import { createField, type FieldHandle, type FieldOptions } from "./field";

const made: FieldHandle[] = [];

afterEach(() => {
  for (const field of made.splice(0)) {
    field.destroy();
  }
  document.body.replaceChildren();
});

/** Until CodeMirror has told the field of a focus change: it waits 10 ms. */
export function settle(): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, 20));
}

/** A field in the page, focused, its cursor at `at` (the end if left out). */
export async function field(doc: string, options: Partial<FieldOptions> = {}, at = doc.length): Promise<FieldHandle> {
  const parent = document.createElement("div");
  document.body.append(parent);
  const handle = createField({ parent, doc, label: "Front", limitBytes: 256 * 1024, onChange: () => undefined, ...options });
  made.push(handle);
  handle.view.dispatch({ selection: { anchor: at } });
  handle.focus();
  await settle();
  return handle;
}

/** Press `key` (as CodeMirror names keys, `Mod-b`) where the editor's keys run; whether one took it. */
export function press(view: EditorView, key: string): boolean {
  const parts = key.split("-");
  const base = parts.pop() ?? "";
  const shift = parts.includes("Shift");
  // A browser sends the shifted character, and the key's code.
  const name = shift && base.length === 1 ? base.toUpperCase() : base;
  const event = new KeyboardEvent("keydown", {
    key: name,
    shiftKey: shift,
    altKey: parts.includes("Alt"),
    metaKey: parts.includes("Mod") && /Mac/.test(navigator.platform),
    ctrlKey: parts.includes("Mod") && !/Mac/.test(navigator.platform),
    bubbles: true,
    cancelable: true,
  });
  if (base.length === 1) {
    Object.defineProperty(event, "keyCode", { value: base.toUpperCase().charCodeAt(0) });
  }
  return runScopeHandlers(view, event, "editor");
}

/** Type `text` as the keyboard would, through the editor's input handlers (so brackets close). */
export function type(view: EditorView, text: string): void {
  for (const ch of text) {
    const { from, to } = view.state.selection.main;
    const handled = view.state.facet(EditorView.inputHandler).some((h) => h(view, from, to, ch, () => view.state.update({ changes: { from, to, insert: ch } })));
    if (!handled) {
      view.dispatch({ changes: { from, to, insert: ch }, selection: { anchor: from + ch.length }, userEvent: "input.type" });
    }
  }
}

/** What the field shows: its lines' text as drawn, marks hidden or not. */
export function shown(view: EditorView): string[] {
  return [...view.contentDOM.querySelectorAll(".cm-line")].map((line) => line.textContent ?? "");
}
