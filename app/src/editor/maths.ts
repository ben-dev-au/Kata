// SPDX-License-Identifier: AGPL-3.0-or-later
// Maths in Markdown, `$...$` and `$$...$$`, and its typeset widget. A
// dollar followed by a space, or a closing one before a digit, isn't maths,
// so prices stay text.
import { tags } from "@lezer/highlight";
import type { MarkdownConfig } from "@lezer/markdown";
import { WidgetType } from "@codemirror/view";
import katex from "katex";

const DOLLAR = 36;
const BACKSLASH = 92;
const SPACE = 32;
const NEWLINE = 10;

export const mathExtension: MarkdownConfig = {
  defineNodes: [{ name: "InlineMath" }, { name: "MathMark", style: tags.processingInstruction }],
  parseInline: [
    {
      name: "InlineMath",
      before: "Emphasis",
      parse(cx, next, pos) {
        if (next !== DOLLAR) {
          return -1;
        }
        const display = cx.char(pos + 1) === DOLLAR;
        const open = display ? 2 : 1;
        const first = cx.char(pos + 1);
        if (!display && (first === SPACE || first === NEWLINE || first === -1)) {
          return -1;
        }
        for (let i = pos + open; i < cx.end; i += 1) {
          const c = cx.char(i);
          if (c === BACKSLASH) {
            i += 1;
            continue;
          }
          if (c !== DOLLAR) {
            continue;
          }
          if (display) {
            if (cx.char(i + 1) === DOLLAR) {
              return cx.addElement(cx.elt("InlineMath", pos, i + 2, [cx.elt("MathMark", pos, pos + 2), cx.elt("MathMark", i, i + 2)]));
            }
          } else {
            if (cx.char(i - 1) === SPACE) {
              return -1;
            }
            const after = cx.char(i + 1);
            if (after >= 48 && after <= 57) {
              continue;
            }
            return cx.addElement(cx.elt("InlineMath", pos, i + 1, [cx.elt("MathMark", pos, pos + 1), cx.elt("MathMark", i, i + 1)]));
          }
        }
        return -1;
      },
    },
  ],
};

/** Typeset maths in place of its source, as KaTeX's MathML. */
export class MathWidget extends WidgetType {
  constructor(
    readonly tex: string,
    readonly display: boolean,
  ) {
    super();
  }

  override eq(other: MathWidget): boolean {
    return other.tex === this.tex && other.display === this.display;
  }

  toDOM(): HTMLElement {
    const span = document.createElement("span");
    span.className = this.display ? "kata-editor-maths kata-editor-maths-display" : "kata-editor-maths";
    // KaTeX's own output, with its links and commands that reach outside turned off.
    span.innerHTML = katex.renderToString(this.tex, { output: "mathml", throwOnError: false, displayMode: this.display, trust: false, strict: "ignore" });
    return span;
  }

  override ignoreEvent(): boolean {
    return false;
  }
}
