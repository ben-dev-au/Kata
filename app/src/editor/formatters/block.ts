// SPDX-License-Identifier: AGPL-3.0-or-later
// Format pressed on a code block: its code formatted in place (one step of
// Undo), else re-indented when no formatter can run, else left as it was.
// Returns what to tell the person.

import type { EditorView } from "@codemirror/view";
import { blockAt } from "../code-blocks";
import { reindent, replaceCode } from "./apply";
import { formatCode, type Tools } from "./index";
import type { Width } from "./types";

function codeAt(view: EditorView, from: number): { info: string; code: string } | null {
  const block = blockAt(view.state, from + 1);
  return block?.from === from ? { info: block.info, code: view.state.sliceDoc(block.codeFrom, Math.max(block.codeFrom, block.codeTo)) } : null;
}

export async function formatBlock(view: EditorView, from: number, width: Width, tools: Tools): Promise<string> {
  const before = codeAt(view, from);
  if (!before) {
    return "";
  }
  const result = await formatCode(before.info, before.code, width, tools);
  // Typed in while the formatter ran: what it formatted is gone.
  const now = codeAt(view, from);
  if (now?.code !== before.code || now.info !== before.info) {
    return "The code changed while it was being formatted, so nothing changed.";
  }
  if (result.ok) {
    return replaceCode(view, from, result.code) ? "Formatted. Undo puts it back." : "Already formatted.";
  }
  if (result.fallback) {
    return reindent(view, from) ? `${result.reason} Re-indented instead.` : result.reason;
  }
  return result.reason;
}
