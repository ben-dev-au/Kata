// SPDX-License-Identifier: AGPL-3.0-or-later
// A code block's code changed as a whole, by a formatter or by re-indenting:
// each is one step of Undo of its own, so Undo restores the code exactly.

import { isolateHistory } from "@codemirror/commands";
import { indentRange } from "@codemirror/language";
import type { EditorView } from "@codemirror/view";
import { blockAt, type CodeBlock } from "../code-blocks";

function blockFrom(view: EditorView, from: number): CodeBlock | null {
  const block = blockAt(view.state, from + 1);
  return block?.from === from ? block : null;
}

/** Put `code` in place of the code of the block at `from`; whether anything changed. */
export function replaceCode(view: EditorView, from: number, code: string): boolean {
  const block = blockFrom(view, from);
  if (!block) {
    return false;
  }
  const to = Math.max(block.codeFrom, block.codeTo);
  if (view.state.sliceDoc(block.codeFrom, to) === code) {
    return false;
  }
  view.dispatch({ changes: { from: block.codeFrom, to, insert: code }, userEvent: "format", annotations: isolateHistory.of("full") });
  return true;
}

/** Indent the code of the block at `from` by its language's own rules; whether anything changed. */
export function reindent(view: EditorView, from: number): boolean {
  const block = blockFrom(view, from);
  if (!block || block.codeTo <= block.codeFrom) {
    return false;
  }
  const changes = indentRange(view.state, block.codeFrom, block.codeTo);
  if (changes.empty) {
    return false;
  }
  view.dispatch({ changes, userEvent: "format", annotations: isolateHistory.of("full") });
  return true;
}
