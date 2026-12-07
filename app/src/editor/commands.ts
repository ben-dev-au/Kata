// SPDX-License-Identifier: AGPL-3.0-or-later
// What the toolbar and shortcuts do to a field's text. Bold, italic and
// bullets use the markers chosen on this device.
import { EditorSelection, type EditorState } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";
import { readSetting } from "../settings/stored";
import { nextClozeNumber } from "./cloze";
import { fieldHooks } from "./hooks";

export const STYLE_KEY = "kata.editor.style";

export interface MarkdownStyle {
  bold: "**" | "__";
  italic: "*" | "_";
  bullet: "-" | "*" | "+";
}

const USUAL: MarkdownStyle = { bold: "**", italic: "*", bullet: "-" };

function pick<T extends string>(value: unknown, allowed: readonly T[], usual: T): T {
  return allowed.find((a) => a === value) ?? usual;
}

/** The markers chosen on this device; any that can't be read are the usual ones. */
export function markdownStyle(): MarkdownStyle {
  let stored: Record<string, unknown> = {};
  try {
    const parsed: unknown = JSON.parse(readSetting(STYLE_KEY) ?? "{}");
    stored = typeof parsed === "object" && parsed !== null ? (parsed as Record<string, unknown>) : {};
  } catch {
    // The usual markers.
  }
  return {
    bold: pick(stored["bold"], ["**", "__"], USUAL.bold),
    italic: pick(stored["italic"], ["*", "_"], USUAL.italic),
    bullet: pick(stored["bullet"], ["-", "*", "+"], USUAL.bullet),
  };
}

/** How many of `char` run back from `pos`, or forward. */
function run(state: EditorState, pos: number, char: string, step: -1 | 1): number {
  let n = 0;
  while (state.sliceDoc(step < 0 ? pos - n - 1 : pos + n, step < 0 ? pos - n : pos + n + 1) === char) {
    n += 1;
  }
  return n;
}

/** Whether `marker` already wraps `from` to `to`. Emphasis counts runs, so `***` is both bold and italic. */
function wrapped(state: EditorState, from: number, to: number, before: string, after: string): boolean {
  const char = before[0] ?? "";
  if (before === after && /^(\*{1,2}|_{1,2})$/.test(before)) {
    const around = Math.min(run(state, from, char, -1), run(state, to, char, 1));
    return before.length === 1 ? around % 2 === 1 : around >= 2;
  }
  return state.sliceDoc(from - before.length, from) === before && state.sliceDoc(to, to + after.length) === after;
}

/** Wrap each selection in `before` and `after`, or take them off if it has them. */
function wrap(view: EditorView, before: string, after = before): boolean {
  const { state } = view;
  view.dispatch(
    state.changeByRange((r) => {
      if (wrapped(state, r.from, r.to, before, after)) {
        return {
          changes: [
            { from: r.from - before.length, to: r.from },
            { from: r.to, to: r.to + after.length },
          ],
          range: EditorSelection.range(r.from - before.length, r.to - before.length),
        };
      }
      return {
        changes: [
          { from: r.from, insert: before },
          { from: r.to, insert: after },
        ],
        range: EditorSelection.range(r.from + before.length, r.to + before.length),
      };
    }),
    { scrollIntoView: true, userEvent: "input" },
  );
  return true;
}

/** Start each selected line with `add`, or take off a start matching `has`. */
function linePrefix(view: EditorView, has: RegExp, add: string): boolean {
  const { state } = view;
  const changes: { from: number; to?: number; insert?: string }[] = [];
  let last = -1;
  for (const r of state.selection.ranges) {
    for (let pos = r.from; pos <= r.to; ) {
      const line = state.doc.lineAt(pos);
      if (line.number !== last) {
        last = line.number;
        const found = has.exec(line.text);
        changes.push(found ? { from: line.from, to: line.from + found[0].length } : { from: line.from, insert: add });
      }
      pos = line.to + 1;
    }
  }
  view.dispatch({ changes, userEvent: "input" });
  return true;
}

export const commands = {
  bold: (view: EditorView) => wrap(view, markdownStyle().bold),
  italic: (view: EditorView) => wrap(view, markdownStyle().italic),
  code: (view: EditorView) => wrap(view, "`"),
  strike: (view: EditorView) => wrap(view, "~~"),
  maths: (view: EditorView) => wrap(view, "$"),
  link: (view: EditorView) => {
    const r = view.state.selection.main;
    const text = view.state.sliceDoc(r.from, r.to) || "link text";
    const url = r.from + text.length + 3;
    view.dispatch({ changes: { from: r.from, to: r.to, insert: `[${text}](https://)` }, selection: { anchor: url, head: url + "https://".length }, userEvent: "input" });
    return true;
  },
  list: (view: EditorView) => linePrefix(view, /^\s*[-*+] /, `${markdownStyle().bullet} `),
  quote: (view: EditorView) => linePrefix(view, /^\s*> ?/, "> "),
  /** Hide the selection as a cloze: the next number, or the last one again when `same`. */
  cloze: (view: EditorView, same: boolean) => {
    const hooks = view.state.facet(fieldHooks);
    const n = hooks.nextCloze ? hooks.nextCloze(same) : nextClozeNumber(view.state.doc.toString(), same);
    const open = `{{c${String(n)}::`;
    const r = view.state.selection.main;
    if (r.empty) {
      view.dispatch({ changes: { from: r.from, insert: `${open}}}` }, selection: { anchor: r.from + open.length }, userEvent: "input" });
      return true;
    }
    return wrap(view, open, "}}");
  },
  /** A code block in the deck's language, around the selected lines or on a new line. */
  codeBlock: (view: EditorView) => {
    const { state } = view;
    const r = state.selection.main;
    const lang = state.facet(fieldHooks).defaultLanguage?.() ?? "";
    const first = state.doc.lineAt(r.from);
    const last = state.doc.lineAt(r.to);
    if (!r.empty) {
      const body = state.sliceDoc(first.from, last.to);
      view.dispatch({ changes: { from: first.from, to: last.to, insert: `\`\`\`${lang}\n${body}\n\`\`\`` }, selection: { anchor: first.from + 4 + lang.length }, userEvent: "input" });
      return true;
    }
    const lead = first.text.length > 0 ? "\n" : "";
    const at = first.text.length > 0 ? first.to : first.from;
    view.dispatch({ changes: { from: at, insert: `${lead}\`\`\`${lang}\n\n\`\`\`` }, selection: { anchor: at + lead.length + 4 + lang.length }, userEvent: "input" });
    return true;
  },
  insert: (view: EditorView, text: string) => {
    view.dispatch(view.state.replaceSelection(text), { userEvent: "input" });
    return true;
  },
};
