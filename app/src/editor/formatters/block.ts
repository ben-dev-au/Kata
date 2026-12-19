// SPDX-License-Identifier: AGPL-3.0-or-later
// Format pressed on a code block: its code formatted in place (one step of
// Undo), else re-indented when no formatter can run, else left as it was.
// Returns what to tell the person.

import { syntaxTree } from "@codemirror/language";
import type { EditorView } from "@codemirror/view";
import { blockAt, languageFor } from "../code-blocks";
import { holdPlace } from "../place";
import { reindent, replaceCode } from "./apply";
import { formatCode, type Tools } from "./index";
import type { Width } from "./types";

function codeAt(view: EditorView, from: number): { info: string; code: string } | null {
  const block = blockAt(view.state, from + 1);
  return block?.from === from ? { info: block.info, code: view.state.sliceDoc(block.codeFrom, Math.max(block.codeFrom, block.codeTo)) } : null;
}

/**
 * Wait until the block's code is parsed in its own language: re-indenting
 * goes by that parse. A language loads on first use, and the parse takes
 * it in a moment later (until then the code is plain text in the fence);
 * two seconds at most, then it goes as it is.
 */
async function parsedIn(view: EditorView, where: () => number | null, info: string): Promise<void> {
  const language = languageFor(info);
  if (!language) {
    return;
  }
  await language.load();
  for (let waited = 0; waited < 2000; waited += 20) {
    const from = where();
    const block = from === null ? null : blockAt(view.state, from + 1);
    if (!block || block.codeTo <= block.codeFrom || syntaxTree(view.state).resolveInner(block.codeFrom, 1).parent?.name !== "FencedCode") {
      return;
    }
    await new Promise((resolve) => setTimeout(resolve, 20));
  }
}

const CHANGED = "The code changed while it was being formatted, so nothing changed.";

export async function formatBlock(view: EditorView, from: number, width: Width, tools: Tools): Promise<string> {
  const before = codeAt(view, from);
  if (!before) {
    return "";
  }
  // Text above the block may change while the formatter runs (another block
  // formatted, for one): the block moves, and is still the one to format.
  const place = holdPlace(view, from);
  /** Where the block is now; `null` if it was typed in or deleted: what was formatted is gone. */
  const unchanged = (): number | null => {
    const at = place.now();
    const now = at === null ? null : codeAt(view, at);
    return now?.code === before.code && now.info === before.info ? at : null;
  };
  try {
    const result = await formatCode(before.info, before.code, width, tools);
    let at = unchanged();
    if (at === null) {
      return CHANGED;
    }
    if (result.ok) {
      return replaceCode(view, at, result.code) ? "Formatted. Undo puts it back." : "Already formatted.";
    }
    if (result.fallback) {
      await parsedIn(view, () => place.now(), before.info);
      at = unchanged();
      if (at === null) {
        return CHANGED;
      }
      return reindent(view, at) ? `${result.reason} Re-indented instead.` : result.reason;
    }
    return result.reason;
  } finally {
    place.release();
  }
}
