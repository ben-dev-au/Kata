// SPDX-License-Identifier: AGPL-3.0-or-later
// The rule for a name the user types for a deck or collection, as the core
// checks it, so a form can say what is wrong before sending.
import { MAX_NAME, type NameProblem } from "./api";

// Control characters, those that reorder the text around them
// (bidirectional embeddings, overrides and isolates), and the invisible
// U+FEFF.
const REFUSED = /[\p{Cc}\u202A-\u202E\u2066-\u2069\uFEFF]/u;

// Unicode whitespace at either end, the set the core's `trim` removes.
// JavaScript's own `trim` differs: it removes U+FEFF and keeps U+0085.
const ENDS = /^\p{White_Space}+|\p{White_Space}+$/gu;

/** `text` with whitespace trimmed from both ends, as the core trims it. */
export function trimmedName(text: string): string {
  return text.replace(ENDS, "");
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
