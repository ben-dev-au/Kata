// SPDX-License-Identifier: AGPL-3.0-or-later
// The lines a selection touches, for commands that act on whole lines.
import type { EditorState, Line, SelectionRange } from "@codemirror/state";

/**
 * Each line the selection touches, once, in order. A selection that ends
 * at a line's start (Shift+Down, a triple click) leaves that line out; an
 * empty one at a line's start is that line.
 */
export function touchedLines(state: EditorState, ranges: readonly SelectionRange[] = state.selection.ranges): Line[] {
  const seen = new Set<number>();
  const lines: Line[] = [];
  for (const r of ranges) {
    const end = !r.empty && state.doc.lineAt(r.to).from === r.to ? r.to - 1 : r.to;
    for (let pos = r.from; pos <= end; ) {
      const line = state.doc.lineAt(pos);
      if (!seen.has(line.number)) {
        seen.add(line.number);
        lines.push(line);
      }
      pos = line.to + 1;
    }
  }
  return lines;
}
