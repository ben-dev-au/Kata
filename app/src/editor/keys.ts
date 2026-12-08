// SPDX-License-Identifier: AGPL-3.0-or-later
// A field's keys. Tab indents only in code and lists, so elsewhere it moves
// on; Esc drops a selection, then leaves the field.
import { closeBracketsKeymap } from "@codemirror/autocomplete";
import { defaultKeymap, historyKeymap, insertNewlineAndIndent } from "@codemirror/commands";
import { Prec, type Extension } from "@codemirror/state";
import { keymap, type EditorView } from "@codemirror/view";
import { blockAt, indent, outdent } from "./code-blocks";
import { commands } from "./commands";
import { fieldHooks } from "./hooks";

const hooksOf = (view: EditorView) => view.state.facet(fieldHooks);

/** The field's keys; `leave` takes focus out of the field when Esc has nothing else to do. */
export function fieldKeys(leave: (view: EditorView) => void): Extension {
  return [
    keymap.of([
      {
        key: "Escape",
        run: (view) => {
          const r = view.state.selection.main;
          if (!r.empty) {
            view.dispatch({ selection: { anchor: r.head } });
            return true;
          }
          if (hooksOf(view).escape?.(view)) {
            return true;
          }
          leave(view);
          return true;
        },
      },
      {
        key: "Tab",
        run: (view) => indent(view) || (hooksOf(view).tab?.(view, 1) ?? false),
        shift: (view) => outdent(view) || (hooksOf(view).tab?.(view, -1) ?? false),
      },
      { key: "Mod-b", run: commands.bold },
      { key: "Mod-i", run: commands.italic },
      { key: "Mod-e", run: commands.code },
      { key: "Mod-Shift-c", run: (view) => commands.cloze(view, false) },
      { key: "Mod-Alt-Shift-c", run: (view) => commands.cloze(view, true) },
      { key: "Mod-Shift-m", run: commands.maths },
      { key: "Mod-Shift-k", run: commands.codeBlock },
      { key: "Mod-k", run: commands.link },
      {
        key: "Shift-Alt-f",
        run: (view) => {
          const block = blockAt(view.state);
          const format = hooksOf(view).format;
          if (!block || !format) {
            return false;
          }
          format(view, block.from);
          return true;
        },
      },
      { key: "Mod-Enter", run: (view) => hooksOf(view).save?.() ?? false },
      ...closeBracketsKeymap,
      ...historyKeymap,
      ...defaultKeymap,
    ]),
    // A table's cells: Enter moves down (outside code), Shift+Enter starts a line.
    Prec.highest(
      keymap.of([
        { key: "Enter", run: (view) => !blockAt(view.state)?.inCode && (hooksOf(view).enter?.(view) ?? false) },
        { key: "Shift-Enter", run: (view) => hooksOf(view).enter !== undefined && insertNewlineAndIndent(view) },
      ]),
    ),
  ];
}
