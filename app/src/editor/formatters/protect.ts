// SPDX-License-Identifier: AGPL-3.0-or-later
// Clozes kept safe through a formatter: each becomes a placeholder the
// language can read (a name inside a line; for whole lines, what the
// language takes there, a comment in most), and goes back exactly once
// formatted, or the format is refused. A cloze inside a string keeps the
// string's quotes working: a formatter picks quotes from what the string
// holds, and the placeholder holds none, so a format that changes how many
// of a quote mark a cloze's answer holds is refused.

import { scanClozes } from "../cloze";

export type Protected =
  | {
      ok: true;
      /** The code with every cloze swapped for its placeholder. */
      text: string;
      /** The formatted text with the clozes back; `moved` if one moved or was lost, `quotes` if a string around one may now end inside it. */
      restore(formatted: string): { code: string } | { refused: "moved" | "quotes" };
      /** A line of `text` as a line of the code given. */
      lineOf(line: number): number;
    }
  | { ok: false; line: number };

const WORD = /[\p{L}\p{N}_$]/u;
const QUOTES = ["'", '"', "`"];

function count(text: string, mark: string): number {
  return text.split(mark).length - 1;
}

/** A prefix no name in `code` starts with, so a placeholder can't be confused with the code's own. */
function prefixFor(code: string): string {
  let prefix = "kataCloze";
  while (code.includes(prefix)) {
    prefix += "_";
  }
  return prefix;
}

function lineAt(code: string, at: number): number {
  let line = 1;
  for (let i = 0; i < at; i += 1) {
    if (code.charCodeAt(i) === 10) {
      line += 1;
    }
  }
  return line;
}

/**
 * Swap `code`'s clozes for placeholders; refused, with its line, when a
 * cloze is inside a word. `wholeLines` makes the placeholder for a cloze
 * that is lines of its own, from a name.
 */
export function protect(code: string, wholeLines: (name: string) => string): Protected {
  const clozes = scanClozes(code);
  const prefix = prefixFor(code);
  const swaps: { placeholder: string; original: string }[] = [];
  /** Quote marks some cloze's answer holds (a hint is never in the code). */
  const held = new Set<string>();
  /** Where a cloze's own line breaks were taken out: the line in `text` they follow, and how many. */
  const folds: { after: number; lines: number }[] = [];
  let text = "";
  let at = 0;
  for (const [i, cloze] of clozes.entries()) {
    const before = code[cloze.from - 1] ?? "";
    const after = code[cloze.to] ?? "";
    if (WORD.test(before) || WORD.test(after)) {
      return { ok: false, line: lineAt(code, cloze.from) };
    }
    const lineStart = code.lastIndexOf("\n", cloze.from - 1) + 1;
    const lineEnd = code.indexOf("\n", cloze.to);
    const alone = code.slice(lineStart, cloze.from).trim() === "" && code.slice(cloze.to, lineEnd < 0 ? code.length : lineEnd).trim() === "";
    // Ended by a letter, so no name is the start of another (`kataCloze1x`, `kataCloze10x`).
    const name = `${prefix}${String(i)}x`;
    const placeholder = alone ? wholeLines(name) : name;
    const original = code.slice(cloze.from, cloze.to);
    text += code.slice(at, cloze.from);
    const breaks = original.split("\n").length - 1;
    if (breaks > 0) {
      folds.push({ after: lineAt(text, text.length), lines: breaks });
    }
    text += placeholder;
    swaps.push({ placeholder, original });
    const answer = code.slice(cloze.contentFrom, cloze.hintFrom ?? cloze.closeFrom);
    for (const mark of QUOTES.filter((q) => answer.includes(q))) {
      held.add(mark);
    }
    at = cloze.to;
  }
  text += code.slice(at);
  return {
    ok: true,
    text,
    restore(formatted) {
      // A string turned to a quote mark an answer holds could now end inside it.
      if ([...held].some((mark) => count(formatted, mark) !== count(text, mark))) {
        return { refused: "quotes" };
      }
      let out = formatted;
      for (const { placeholder, original } of swaps) {
        if (out.split(placeholder).length !== 2) {
          return { refused: "moved" };
        }
        out = out.replace(placeholder, () => original);
      }
      return { code: out };
    },
    lineOf(line) {
      return line + folds.filter((f) => f.after < line).reduce((sum, f) => sum + f.lines, 0);
    },
  };
}
