// SPDX-License-Identifier: AGPL-3.0-or-later
// Fenced code blocks: each block's language (loaded on first use), where
// the cursor is, indenting by the language's own unit, and the bar that
// names the language.
import { LanguageDescription, syntaxTree, type LanguageSupport } from "@codemirror/language";
import type { EditorState } from "@codemirror/state";
import { indentLess, indentMore } from "@codemirror/commands";
import { WidgetType, type EditorView } from "@codemirror/view";
import type { SyntaxNode } from "@lezer/common";
import { fieldHooks } from "./hooks";

export interface CodeLanguage {
  id: string;
  name: string;
  aliases: readonly string[];
  /** Spaces per level, or one tab when `tabs`. */
  indent: number;
  tabs: boolean;
  /** Its grammar, loaded once; `null` for plain text. */
  description: LanguageDescription | null;
  load(): Promise<LanguageSupport | null>;
}

function language(id: string, name: string, aliases: string[], indent: number, tabs: boolean, load: (() => Promise<LanguageSupport>) | null): CodeLanguage {
  const description = load ? LanguageDescription.of({ name, alias: aliases, load }) : null;
  return { id, name, aliases, indent, tabs, description, load: () => (description ? description.load() : Promise.resolve(null)) };
}

export const LANGUAGES: readonly CodeLanguage[] = [
  language("python", "Python", ["python", "py"], 4, false, async () => (await import("@codemirror/lang-python")).python()),
  language("javascript", "JavaScript", ["javascript", "js", "jsx", "mjs"], 2, false, async () => (await import("@codemirror/lang-javascript")).javascript({ jsx: true })),
  language("typescript", "TypeScript", ["typescript", "ts", "tsx"], 2, false, async () => (await import("@codemirror/lang-javascript")).javascript({ typescript: true, jsx: true })),
  language("rust", "Rust", ["rust", "rs"], 4, false, async () => (await import("@codemirror/lang-rust")).rust()),
  language("sql", "SQL", ["sql", "postgres", "sqlite"], 2, false, async () => (await import("@codemirror/lang-sql")).sql()),
  language("go", "Go", ["go", "golang"], 4, true, async () => (await import("@codemirror/lang-go")).go()),
  language("java", "Java", ["java"], 4, false, async () => (await import("@codemirror/lang-java")).java()),
  language("cpp", "C and C++", ["cpp", "c++", "c", "h", "hpp", "cc"], 4, false, async () => (await import("@codemirror/lang-cpp")).cpp()),
  language("css", "CSS", ["css"], 2, false, async () => (await import("@codemirror/lang-css")).css()),
  language("html", "HTML", ["html", "xml", "svg"], 2, false, async () => (await import("@codemirror/lang-html")).html()),
  language("json", "JSON", ["json", "jsonc"], 2, false, async () => (await import("@codemirror/lang-json")).json()),
  language("text", "Plain text", ["text", "txt", "plain", "plaintext"], 4, false, null),
];

const byAlias = new Map(LANGUAGES.flatMap((l) => l.aliases.map((a) => [a, l] as const)));

/** The language a fence's info names (its first word, any case), or `null`. */
/** What a block or a deck can be set to: plain text first, as no language at all. */
export const LANGUAGE_CHOICES: readonly { id: string; name: string }[] = [
  { id: "", name: "Plain text" },
  ...LANGUAGES.filter((l) => l.description !== null).map(({ id, name }) => ({ id, name })),
];

/** The choice `info` names: `""` for plain text, or a language not known. */
export function chosenLanguage(info: string): string {
  const found = languageFor(info);
  return found?.description ? found.id : "";
}

export function languageFor(info: string): CodeLanguage | null {
  return byAlias.get(info.trim().toLowerCase().split(/\s+/)[0] ?? "") ?? null;
}

/** For Markdown: the grammar for a fence's info. */
export function codeLanguages(info: string): LanguageDescription | null {
  return languageFor(info)?.description ?? null;
}

const FENCE = /^\s*(`{3,}|~{3,})\s*$/;

export interface CodeBlock {
  from: number;
  to: number;
  info: string;
  infoFrom: number;
  infoTo: number;
  /** The code itself, between the fences. */
  codeFrom: number;
  codeTo: number;
  /** Whether `pos` is in the code, not on a fence. */
  inCode: boolean;
}

/** The code block at `pos` (the cursor by default), or `null`. */
export function blockAt(state: EditorState, pos = state.selection.main.head): CodeBlock | null {
  for (let node: SyntaxNode | null = syntaxTree(state).resolve(pos, -1); node; node = node.parent) {
    if (node.name !== "FencedCode") {
      continue;
    }
    const info = node.getChild("CodeInfo");
    const first = state.doc.lineAt(node.from);
    const last = state.doc.lineAt(node.to);
    const closed = last.number > first.number && FENCE.test(last.text);
    return {
      from: node.from,
      to: node.to,
      info: info ? state.sliceDoc(info.from, info.to) : "",
      infoFrom: info ? info.from : first.to,
      infoTo: info ? info.to : first.to,
      codeFrom: Math.min(first.to + 1, node.to),
      codeTo: closed ? last.from - 1 : node.to,
      inCode: pos > first.to && (!closed || pos < last.from),
    };
  }
  return null;
}

/** Set the language of the block starting at `blockFrom` (empty for none); whether there was one. */
export function setBlockLanguage(view: EditorView, blockFrom: number, id: string): boolean {
  const block = blockAt(view.state, blockFrom + 1);
  if (block?.from !== blockFrom) {
    return false;
  }
  view.dispatch({ changes: { from: block.infoFrom, to: block.infoTo, insert: id }, userEvent: "input" });
  return true;
}

/** One level of indent where the cursor is: the code's language's, or two spaces in prose. */
export function indentUnitAt(state: EditorState): string {
  const block = blockAt(state);
  if (!block) {
    return "  ";
  }
  const lang = languageFor(block.info);
  return lang?.tabs ? "\t" : " ".repeat(lang?.indent ?? 4);
}

function inList(state: EditorState): boolean {
  for (let node: SyntaxNode | null = syntaxTree(state).resolve(state.selection.main.head, -1); node; node = node.parent) {
    if (node.name === "ListItem") {
      return true;
    }
  }
  return false;
}

/** The lines the selection touches, once each. */
function selectedLines(state: EditorState): { from: number; text: string }[] {
  const seen = new Set<number>();
  const lines: { from: number; text: string }[] = [];
  for (const range of state.selection.ranges) {
    for (let pos = range.from; pos <= range.to; ) {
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

/** Tab: indent code by its unit, or a list item a level; anything else is left for the field's owner. */
export function indent(view: EditorView): boolean {
  const { state } = view;
  if (blockAt(state)?.inCode) {
    const unit = indentUnitAt(state);
    if (state.selection.ranges.every((r) => r.empty)) {
      view.dispatch(state.replaceSelection(unit), { userEvent: "input.indent" });
    } else {
      view.dispatch({ changes: selectedLines(state).map((line) => ({ from: line.from, insert: unit })), userEvent: "input.indent" });
    }
    return true;
  }
  return inList(state) && indentMore(view);
}

/** Shift+Tab: the other way. */
export function outdent(view: EditorView): boolean {
  const { state } = view;
  if (blockAt(state)?.inCode) {
    const unit = indentUnitAt(state);
    const lead = unit === "\t" ? /^\t/ : new RegExp(`^ {1,${String(unit.length)}}`);
    const changes = selectedLines(state).flatMap((line) => {
      const found = lead.exec(line.text);
      return found ? [{ from: line.from, to: line.from + found[0].length }] : [];
    });
    if (changes.length > 0) {
      view.dispatch({ changes, userEvent: "delete.dedent" });
    }
    return true;
  }
  return inList(state) && indentLess(view);
}

/**
 * The bar over a code block: its language, a button to change it, and
 * Format. Mouse only: the keyboard has the toolbar and Shift+Alt+F.
 */
export class CodeBar extends WidgetType {
  constructor(
    readonly info: string,
    readonly blockFrom: number,
  ) {
    super();
  }

  override eq(other: CodeBar): boolean {
    return other.info === this.info && other.blockFrom === this.blockFrom;
  }

  toDOM(view: EditorView): HTMLElement {
    const name = languageFor(this.info)?.name ?? (this.info.trim() || "Plain text");
    const bar = document.createElement("span");
    bar.className = "kata-editor-codebar";
    const button = document.createElement("button");
    button.type = "button";
    button.tabIndex = -1;
    button.className = "kata-editor-language";
    button.textContent = name;
    button.setAttribute("aria-label", `Code language: ${name}. Change`);
    button.addEventListener("mousedown", (event) => {
      event.preventDefault();
    });
    button.addEventListener("click", (event) => {
      event.preventDefault();
      view.state.facet(fieldHooks).languageMenu?.(view, this.blockFrom, button);
    });
    const format = document.createElement("button");
    format.type = "button";
    format.tabIndex = -1;
    format.className = "kata-editor-format";
    format.textContent = "Format";
    format.addEventListener("mousedown", (event) => {
      event.preventDefault();
    });
    format.addEventListener("click", (event) => {
      event.preventDefault();
      view.state.facet(fieldHooks).format?.(view, this.blockFrom);
    });
    bar.append(button, format);
    return bar;
  }

  override ignoreEvent(): boolean {
    return true;
  }
}
