// SPDX-License-Identifier: AGPL-3.0-or-later
// Live preview: Markdown's marks hide except on the lines being edited;
// clozes, maths and bullets show as they will read. Only what is on screen
// is decorated, so a long card types as quickly as a short one.
import { syntaxTree } from "@codemirror/language";
import { StateEffect, StateField, type Range } from "@codemirror/state";
import { Decoration, ViewPlugin, WidgetType, type DecorationSet, type EditorView, type ViewUpdate } from "@codemirror/view";
import { scanClozes, type Cloze } from "./cloze";
import { CodeBar } from "./code-blocks";
import { MathWidget } from "./maths";

export const setLive = StateEffect.define<boolean>();

/** Whether marks hide (live preview) or show as typed (source). */
export const liveField = StateField.define<boolean>({
  create: () => true,
  update: (live, tr) => tr.effects.reduce((on, e) => (e.is(setLive) ? e.value : on), live),
});

/** A cloze's number, shown only when a card has more than one. */
class ClozeNumber extends WidgetType {
  constructor(readonly n: number) {
    super();
  }

  override eq(other: ClozeNumber): boolean {
    return other.n === this.n;
  }

  toDOM(): HTMLElement {
    const sup = document.createElement("sup");
    sup.className = "kata-editor-cloze-number";
    sup.textContent = String(this.n);
    sup.setAttribute("aria-label", `cloze ${String(this.n)}`);
    return sup;
  }
}

class Bullet extends WidgetType {
  override eq(): boolean {
    return true;
  }

  toDOM(): HTMLElement {
    const span = document.createElement("span");
    span.className = "kata-editor-bullet";
    span.textContent = "•";
    return span;
  }
}

const INLINE_MARKS = new Set(["EmphasisMark", "StrikethroughMark", "CodeMark", "MathMark"]);
const INLINE = new Set(["Emphasis", "StrongEmphasis", "Strikethrough", "InlineCode", "Link"]);
const FENCE = /^\s*(`{3,}|~{3,})\s*$/;

/** The decorations for what is on screen. */
function decorate(view: EditorView, clozes: readonly Cloze[]): DecorationSet {
  const { state } = view;
  const live = state.field(liveField);
  const { doc } = state;
  const out: Range<Decoration>[] = [];
  // Marks show on every line a selection touches, while the field is being typed in.
  const ranges = view.hasFocus ? state.selection.ranges : [];
  const editing = (from: number, to: number) => {
    const start = doc.lineAt(from).from;
    const end = doc.lineAt(to).to;
    return ranges.some((r) => r.from <= end && r.to >= start);
  };
  const hiding = (from: number, to: number) => live && !editing(from, to);
  const hide = (from: number, to: number) => {
    // A plugin may not hide a line break; such a span shows as typed.
    if (to > from && !doc.sliceString(from, to).includes("\n")) {
      out.push(Decoration.replace({}).range(from, to));
    }
  };
  const mark = (cls: string, from: number, to: number) => {
    if (to > from) {
      out.push(Decoration.mark({ class: cls }).range(from, to));
    }
  };
  const line = (cls: string, pos: number) => out.push(Decoration.line({ class: cls }).range(doc.lineAt(pos).from));
  const typeset: [number, number][] = [];
  const { from, to } = view.viewport;
  syntaxTree(state).iterate({
    from,
    to,
    enter(node) {
      const name = node.name;
      if (/^ATXHeading\d$/.test(name)) {
        line(`kata-editor-heading kata-editor-h${name.slice(-1)}`, node.from);
        const marker = node.node.getChild("HeaderMark");
        if (marker && hiding(node.from, node.from)) {
          hide(marker.from, Math.min(marker.to + 1, node.to));
        }
        return;
      }
      if (INLINE.has(name)) {
        if (name === "InlineCode") {
          mark("kata-editor-inline-code", node.from, node.to);
        }
        if (!hiding(node.from, node.to)) {
          return;
        }
        const kids = [];
        for (let kid = node.node.firstChild; kid; kid = kid.nextSibling) {
          kids.push(kid);
        }
        if (name === "Link") {
          const open = kids[0];
          const close = kids.find((kid, i) => kid.name === "LinkMark" && i > 0);
          if (open && close) {
            hide(open.from, open.to);
            hide(close.from, node.to);
            mark("kata-editor-link", open.to, close.from);
          }
          return false;
        }
        for (const kid of kids) {
          if (INLINE_MARKS.has(kid.name)) {
            hide(kid.from, kid.to);
          }
        }
        return;
      }
      if (name === "InlineMath") {
        const raw = doc.sliceString(node.from, node.to);
        const display = raw.startsWith("$$");
        const tex = raw.slice(display ? 2 : 1, display ? -2 : -1);
        if (hiding(node.from, node.to) && tex.trim() !== "" && !raw.includes("\n")) {
          out.push(Decoration.replace({ widget: new MathWidget(tex, display) }).range(node.from, node.to));
          typeset.push([node.from, node.to]);
        } else {
          mark("kata-editor-maths-source", node.from, node.to);
        }
        return false;
      }
      if (name === "FencedCode") {
        const first = doc.lineAt(node.from);
        const last = doc.lineAt(node.to);
        const closed = last.number > first.number && FENCE.test(last.text);
        const off = hiding(node.from, node.to);
        for (let n = first.number; n <= last.number; n += 1) {
          const edge = n === first.number ? " kata-editor-code-top" : n === last.number ? " kata-editor-code-end" : "";
          // A hidden closing fence leaves only the panel's foot, not an empty line.
          const shut = off && closed && n === last.number ? " kata-editor-code-shut" : "";
          line(`kata-editor-code${edge}${shut}`, doc.line(n).from);
        }
        if (off) {
          hide(first.from, first.to);
          if (closed) {
            hide(last.from, last.to);
          }
        } else {
          mark("kata-editor-fence", first.from, first.to);
          if (closed) {
            mark("kata-editor-fence", last.from, last.to);
          }
        }
        const info = node.node.getChild("CodeInfo");
        out.push(Decoration.widget({ widget: new CodeBar(info ? doc.sliceString(info.from, info.to) : "", node.from), side: 1 }).range(first.to));
        return false;
      }
      if (name === "Blockquote") {
        for (let pos = node.from; pos <= node.to; ) {
          const quoted = doc.lineAt(pos);
          line("kata-editor-quote", quoted.from);
          pos = quoted.to + 1;
        }
        return;
      }
      if (name === "QuoteMark") {
        if (hiding(node.from, node.from)) {
          const space = doc.sliceString(node.to, node.to + 1) === " " ? 1 : 0;
          hide(node.from, Math.min(node.to + space, doc.lineAt(node.from).to));
        }
        return;
      }
      if (name === "ListMark") {
        if (/^[-*+]$/.test(doc.sliceString(node.from, node.to)) && hiding(node.from, node.from)) {
          out.push(Decoration.replace({ widget: new Bullet() }).range(node.from, node.to));
        } else {
          mark("kata-editor-list-mark", node.from, node.to);
        }
        return;
      }
      if (name === "HorizontalRule") {
        line("kata-editor-rule", node.from);
        if (hiding(node.from, node.from)) {
          hide(node.from, node.to);
        }
      }
      return;
    },
  });
  // Clozes, code included; none inside typeset maths.
  const many = new Set(clozes.map((c) => c.number)).size > 1;
  for (const c of clozes) {
    if (c.to < from || c.from > to || typeset.some(([a, b]) => c.from >= a && c.to <= b)) {
      continue;
    }
    if (hiding(c.from, c.to)) {
      hide(c.from, c.contentFrom);
      if (many && !doc.sliceString(c.hintFrom ?? c.closeFrom, c.to).includes("\n")) {
        out.push(Decoration.replace({ widget: new ClozeNumber(c.number) }).range(c.hintFrom ?? c.closeFrom, c.to));
      } else {
        hide(c.hintFrom ?? c.closeFrom, c.to);
      }
      mark("kata-editor-cloze", c.contentFrom, c.hintFrom ?? c.closeFrom);
    } else {
      mark("kata-editor-cloze-mark", c.from, c.contentFrom);
      mark("kata-editor-cloze", c.contentFrom, c.hintFrom ?? c.closeFrom);
      mark("kata-editor-cloze-mark", c.hintFrom ?? c.closeFrom, c.to);
    }
  }
  return Decoration.set(out, true);
}

function treeMoved(update: ViewUpdate): boolean {
  return syntaxTree(update.startState) !== syntaxTree(update.state);
}

function liveChanged(update: ViewUpdate): boolean {
  return update.transactions.some((tr) => tr.effects.some((e) => e.is(setLive)));
}

class LivePreview {
  decorations: DecorationSet;
  #clozes: Cloze[];

  constructor(view: EditorView) {
    this.#clozes = scanClozes(view.state.doc.toString());
    this.decorations = decorate(view, this.#clozes);
  }

  update(update: ViewUpdate): void {
    if (update.docChanged) {
      this.#clozes = scanClozes(update.state.doc.toString());
    }
    if (update.docChanged || update.selectionSet || update.viewportChanged || update.focusChanged || treeMoved(update) || liveChanged(update)) {
      this.decorations = decorate(update.view, this.#clozes);
    }
  }
}

export const livePreview = [liveField, ViewPlugin.fromClass(LivePreview, { decorations: (plugin) => plugin.decorations })];
