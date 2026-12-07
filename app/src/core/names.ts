// SPDX-License-Identifier: AGPL-3.0-or-later
// The rule for a name the user types for a deck or collection, as the core
// checks it, so a form can say what is wrong before sending.
import { MAX_NAME, type NameProblem } from "./api";

// Control characters, those that reorder the text around them
// (bidirectional embeddings, overrides and isolates), and the invisible
// U+FEFF.
const REFUSED = /[\p{Cc}\u202A-\u202E\u2066-\u2069\uFEFF]/u;

// Unicode whitespace, the set the core's `trim` removes from each end.
// JavaScript's own `trim` differs: it removes U+FEFF and keeps U+0085.
const SPACE = /\p{White_Space}/u;

/**
 * `text` with whitespace trimmed from both ends, as the core trims it.
 * Walked in from each end: a pattern anchored at the end tries every
 * place in a long gap, in time that grows with its square. Every
 * whitespace character is one UTF-16 unit, so the cut never splits one.
 */
export function trimmedName(text: string): string {
  let start = 0;
  let end = text.length;
  while (start < end && SPACE.test(text.charAt(start))) {
    start += 1;
  }
  while (end > start && SPACE.test(text.charAt(end - 1))) {
    end -= 1;
  }
  return text.slice(start, end);
}

/** What is wrong with `text` as a name, once trimmed; `null` if nothing. */
export function nameProblem(text: string): NameProblem | null {
  const name = trimmedName(text);
  if (name === "") {
    return "empty";
  }
  if (REFUSED.test(name)) {
    return "control";
  }
  return [...name].length > MAX_NAME ? "long" : null;
}
