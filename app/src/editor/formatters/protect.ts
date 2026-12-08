// SPDX-License-Identifier: AGPL-3.0-or-later
// Clozes kept safe through a formatter: each becomes a placeholder the
// language can read (a name inside a line; for whole lines, what the
// language takes there, a comment in most), and goes back exactly once
// formatted, or the format is refused. A cloze inside a string keeps the
// string's quotes working: a formatter picks quotes from what the string
// holds, and the placeholder holds none, so a format that turns the string
// around a cloze to a quote mark its answer holds is refused.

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
const QUOTES = new Set(["'", '"', "`"]);

/**
 * The quote mark of the string `text[from, to)` sits in, read along its
 * line from the line's start (a string on one line, a backslash escaping
 * the next mark); `null` outside any.
 */
function stringAround(text: string, from: number, to: number): string | null {
  let open: string | null = null;
  for (let i = text.lastIndexOf("\n", from - 1) + 1; i < from; i += 1) {
    const c = text[i] ?? "";
    if (open !== null && c === "\\") {
      i += 1;
    } else if (open === null && QUOTES.has(c)) {
      open = c;
    } else if (c === open) {
      open = null;
    }
  }
  // Only a string that closes after it on the same line.
  const end = text.indexOf("\n", to);
  return open !== null && text.slice(to, end < 0 ? text.length : end).includes(open) ? open : null;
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
  /** Each swap, with its answer (a hint is never in the code) and the string it sits in, if any. */
  const swaps: { placeholder: string; original: string; answer: string; at: number; quoted: string | null }[] = [];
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
    const answer = code.slice(cloze.contentFrom, cloze.hintFrom ?? cloze.closeFrom);
    swaps.push({ placeholder, original, answer, at: text.length - placeholder.length, quoted: null });
    at = cloze.to;
  }
  text += code.slice(at);
  for (const swap of swaps) {
    swap.quoted = stringAround(text, swap.at, swap.at + swap.placeholder.length);
  }
  return {
    ok: true,
    text,
    restore(formatted) {
      let out = formatted;
      for (const { placeholder, original, answer, quoted } of swaps) {
        if (out.split(placeholder).length !== 2) {
          return { refused: "moved" };
        }
        // A string around the cloze turned to a quote mark its answer holds would end inside it.
        const at = out.indexOf(placeholder);
        const now = quoted === null ? null : stringAround(out, at, at + placeholder.length);
        if (now !== null && now !== quoted && answer.includes(now)) {
          return { refused: "quotes" };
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
