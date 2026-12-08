// SPDX-License-Identifier: AGPL-3.0-or-later
// Format one code block in its language, on the device and offline. Each
// formatter loads the first time it's used; clozes are kept safe through it.

import { languageFor } from "../code-blocks";
import type { Parser, SyntaxNode } from "@lezer/common";
import { protect, type Strings } from "./protect";
import { rust, type Rustfmt } from "./rustfmt";
import { DEFAULT_WIDTH, type FormatOptions, type Run, Unavailable, Unreadable, type Width } from "./types";

export { DEFAULT_WIDTH, type Width } from "./types";

/**
 * `fallback` when no formatter could run (none for the language, or not
 * here): the language's own indenting is the next best.
 */
export type FormatResult = { ok: true; code: string } | { ok: false; line: number | null; reason: string; fallback?: true };

/** What some formatters need from the app. */
export interface Tools {
  /** The computer's rustfmt; missing on phones and the web. */
  rustfmt?: Rustfmt;
  /** clang-format's bytes, downloading after asking; throws `Unavailable` saying why not. */
  clang?: () => Promise<Uint8Array>;
}

function clangFor(file: "main.cpp" | "main.java"): Formatter["load"] {
  return async (tools) => {
    if (!tools.clang) {
      throw new Unavailable("The C, C++ and Java formatter isn't here.");
    }
    return (await import("./clang")).clang(file, tools.clang);
  };
}

interface Formatter {
  load(tools: Tools): Promise<Run>;
  /** The placeholder for a cloze that is lines of its own. */
  wholeLines(name: string): string;
}

const slashes = (name: string) => `// ${name}`;

const FORMATTERS: Readonly<Record<string, Formatter>> = {
  javascript: { load: async () => (await import("./prettier")).javascript, wholeLines: slashes },
  typescript: { load: async () => (await import("./prettier")).typescript, wholeLines: slashes },
  json: { load: async () => (await import("./prettier")).json, wholeLines: slashes },
  css: { load: async () => (await import("./prettier")).css, wholeLines: (name) => `/* ${name} */` },
  sql: { load: async () => (await import("./sql")).sql, wholeLines: (name) => `-- ${name}` },
  // A block holding only a comment can't be read in Python: a bare name can.
  python: { load: async () => (await import("./ruff")).python, wholeLines: (name) => name },
  go: { load: async () => (await import("./gofmt")).go, wholeLines: slashes },
  rust: {
    load: (tools) => (tools.rustfmt ? Promise.resolve(rust(tools.rustfmt)) : Promise.reject(new Unavailable("Rust is formatted on a computer only."))),
    wholeLines: slashes,
  },
  cpp: { load: clangFor("main.cpp"), wholeLines: slashes },
  java: { load: clangFor("main.java"), wholeLines: slashes },
};

/**
 * Strings read by the language's own parser, so comments, regexes, template
 * literals and strings over several lines are told apart as the language
 * does. A string node (or a JSX attribute's value) has its quote as its
 * first mark, after any prefix (`f`, `r`, `b`, `R`, `u8`).
 */
export function stringsBy(parser: Parser): Strings {
  return (text) => {
    const tree = parser.parse(text);
    let clean = true;
    tree.iterate({
      enter: (node) => {
        if (node.type.isError) {
          clean = false;
        }
        return clean;
      },
    });
    const at = (at: number): string | null => {
      for (let node: SyntaxNode | null = tree.resolveInner(at, 1); node; node = node.parent) {
        if (/string|textblock|jsxattributevalue/i.test(node.type.name)) {
          const mark = /^[A-Za-z0-9_]*(['"`])/.exec(text.slice(node.from, node.to))?.[1];
          if (mark) {
            return mark;
          }
        }
      }
      return null;
    };
    return { clean, at };
  };
}

/** Whether `language` (a language's id) has a formatter that runs here. */
export function canFormat(language: string): boolean {
  return Object.hasOwn(FORMATTERS, language);
}

/**
 * `code` formatted as `language` (a language's id) at `width`. Nothing is
 * changed unless every cloze comes back exactly where it was.
 */
export async function formatCode(language: string, code: string, width: Width = DEFAULT_WIDTH, tools: Tools = {}): Promise<FormatResult> {
  const known = languageFor(language);
  if (!known?.description) {
    return { ok: false, line: null, reason: "This block has no language to format.", fallback: true };
  }
  const formatter = Object.hasOwn(FORMATTERS, known.id) ? FORMATTERS[known.id] : undefined;
  if (!formatter) {
    return { ok: false, line: null, reason: `${known.name} has no formatter here yet.`, fallback: true };
  }
  const kept = protect(code, (name) => formatter.wholeLines(name));
  if (!kept.ok) {
    return { ok: false, line: kept.line, reason: `Line ${String(kept.line)} has a cloze inside a word. Put the whole word in the cloze to format.` };
  }
  const options: FormatOptions = { width, indent: known.indent, tabs: known.tabs };
  let formatted: string;
  try {
    formatted = await (await formatter.load(tools))(kept.text, options);
  } catch (error) {
    if (error instanceof Unreadable) {
      const line = error.line === null ? null : kept.lineOf(error.line);
      const reason = line === null ? `This ${known.name} can't be read, so nothing changed.` : `Line ${String(line)} can't be read as ${known.name}, so nothing changed.`;
      return { ok: false, line, reason };
    }
    if (error instanceof Unavailable) {
      return { ok: false, line: null, reason: error.message, fallback: true };
    }
    return { ok: false, line: null, reason: `The ${known.name} formatter stopped, so nothing changed.` };
  }
  let strings: Strings = () => ({ clean: true, at: () => null });
  if (kept.quotes) {
    try {
      strings = stringsBy((await known.description.load()).language.parser);
    } catch {
      return { ok: false, line: null, reason: `${known.name} couldn't be read to check its strings, so nothing changed.` };
    }
  }
  const back = kept.restore(formatted.replace(/\n+$/, ""), strings);
  if ("code" in back) {
    return { ok: true, code: back.code };
  }
  return {
    ok: false,
    line: null,
    reason: back.refused === "moved" ? "A cloze would have moved, so nothing changed." : "A cloze in a string would have changed the string's quotes, so nothing changed.",
  };
}
