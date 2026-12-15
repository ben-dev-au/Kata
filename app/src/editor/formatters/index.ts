// SPDX-License-Identifier: AGPL-3.0-or-later
// Format one code block in its language, on the device and offline. Each
// formatter loads the first time it's used; clozes are kept safe through it.

import { scanClozes } from "../cloze";
import { languageFor } from "../code-blocks";
import type { LanguageDescription } from "@codemirror/language";
import type { Parser } from "@lezer/common";
import { protect, reveal } from "./protect";
import type { OptionalFormatter } from "../../core/api";
import { rust, type Rustfmt } from "./rustfmt";
import { DEFAULT_WIDTH, type FormatOptions, type Run, Unavailable, Unreadable, type Width } from "./types";

export { DEFAULT_WIDTH, type Width } from "./types";

/**
 * `fallback` when no formatter could run (none for the language, or not
 * here): the language's own indenting is the next best.
 */
export type FormatResult = { ok: true; code: string } | { ok: false; line: number | null; reason: string; fallback?: true };

/** What some formatters need from the app. */
/** The tools of `tools` this build has; formatting with one left out says why not. */
export function offeredTools(tools: Tools, formatters: readonly OptionalFormatter[]): Tools {
  const offered: Tools = {};
  if (tools.rustfmt && formatters.includes("rustfmt")) offered.rustfmt = tools.rustfmt;
  if (tools.clang && formatters.includes("clang")) offered.clang = tools.clang;
  return offered;
}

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

const CLOSERS = new Set([")", "]", "}"]);

/**
 * What `code` is to the language, with layout left out: each node's name,
 * and each token's text, without the comma a wrapped list gains before its
 * closing bracket.
 */
function shape(parser: Parser, code: string): string {
  const parts: { name: string; text: string | null }[] = [];
  parser.parse(code).iterate({
    enter: (node) => {
      parts.push({ name: node.type.name, text: node.node.firstChild ? null : code.slice(node.from, node.to) });
    },
  });
  const tokens = parts.filter((p) => p.text !== null);
  const trailing = new Set(tokens.filter((t, i) => t.name === "," && CLOSERS.has(tokens[i + 1]?.name ?? "")));
  return parts
    .filter((p) => !trailing.has(p))
    .map((p) => (p.text === null ? p.name : `${p.name} ${JSON.stringify(p.text)}`))
    .join("\n");
}

/** Each cloze in `code`, as written. */
function clozesIn(code: string): string[] {
  return scanClozes(code).map((cloze) => code.slice(cloze.from, cloze.to));
}

/**
 * Whether `after`, formatted from `before`, does the same with its clozes
 * shown. A placeholder stands in for code the formatter can't see, so it
 * can drop brackets around it, join a line onto a comment it ends with, or
 * turn a string's quotes to one it holds. Both, shown and formatted, must
 * read the same to the language (layout aside, as a placeholder longer
 * than its answer can wrap a line). `unshown` when `before` shown can't be
 * read, so nothing can be checked; a formatter that stops throws.
 */
async function sameShown(run: Run, options: FormatOptions, language: LanguageDescription, before: string, after: string): Promise<"same" | "changed" | "unshown"> {
  const read = async (code: string): Promise<string | null> => {
    try {
      return await run(code, options);
    } catch (error) {
      if (error instanceof Unreadable) {
        return null;
      }
      throw error;
    }
  };
  const expected = await read(reveal(before));
  if (expected === null) {
    return "unshown";
  }
  const got = await read(reveal(after));
  if (got === null) {
    return "changed";
  }
  if (got === expected) {
    return "same";
  }
  const parser = (await language.load()).language.parser;
  return shape(parser, got) === shape(parser, expected) ? "same" : "changed";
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
  let run: Run;
  try {
    run = await formatter.load(tools);
    formatted = await run(kept.text, options);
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
  const back = kept.restore(formatted.replace(/\n+$/, ""));
  if (back === null) {
    return { ok: false, line: null, reason: "A cloze would have moved, so nothing changed." };
  }
  if (back === code) {
    return { ok: true, code: back };
  }
  // Put back as written, every cloze still reads as itself, and no new one
  // appears: a brace closed up against one would end it a brace later, or
  // close a stray opener.
  const clozes = clozesIn(code);
  const now = clozesIn(back);
  if (now.length !== clozes.length || now.some((cloze, i) => cloze !== clozes[i])) {
    return { ok: false, line: null, reason: "A cloze would have changed, so nothing changed." };
  }
  if (clozes.length === 0) {
    return { ok: true, code: back };
  }
  let same: "same" | "changed" | "unshown";
  try {
    same = await sameShown(run, options, known.description, code, back);
  } catch {
    return { ok: false, line: null, reason: `The ${known.name} formatter stopped, so nothing changed.` };
  }
  if (same === "unshown") {
    return { ok: false, line: null, reason: "With its clozes shown, this code can't be read to check the format, so nothing changed." };
  }
  if (same === "changed") {
    return { ok: false, line: null, reason: "Kata couldn't confirm the format keeps what the code does with its clozes shown, so nothing changed." };
  }
  return { ok: true, code: back };
}
