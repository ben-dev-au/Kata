// SPDX-License-Identifier: AGPL-3.0-or-later
// The rule for a name the user types for a deck or collection, as the core
// checks it, so a form can say what is wrong before sending.
import { MAX_NAME, type NameProblem } from "./api";

// Control characters, the line and paragraph separators, those that
// reorder the text around them (bidirectional embeddings, overrides and
// isolates), and the invisible U+FEFF.
const REFUSED = /[\p{Cc}\u2028\u2029\u202A-\u202E\u2066-\u2069\uFEFF]/u;

// Characters that show nothing (Unicode's default ignorables, less those
// refused above). Fine inside a name (joiners make emoji and Persian
// words), but a name of only these looks empty. The core holds the same
// list.
const UNSEEN: readonly (readonly [number, number])[] = [
  [0x00ad, 0x00ad],
  [0x034f, 0x034f],
  [0x061c, 0x061c],
  [0x115f, 0x1160],
  [0x17b4, 0x17b5],
  [0x180b, 0x180f],
  [0x200b, 0x200f],
  [0x2060, 0x2065],
  [0x206a, 0x206f],
  [0x3164, 0x3164],
  [0xfe00, 0xfe0f],
  [0xffa0, 0xffa0],
  [0x1bca0, 0x1bca3],
  [0x1d173, 0x1d17a],
  [0xe0000, 0xe0fff],
];

/** Whether the character `c` shows nothing (see `UNSEEN`). */
function unseen(c: string): boolean {
  const point = c.codePointAt(0) ?? 0;
  return UNSEEN.some(([first, last]) => point >= first && point <= last);
}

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
  if ([...name].every((c) => unseen(c) || SPACE.test(c))) {
    return "empty";
  }
  if (REFUSED.test(name)) {
    return "control";
  }
  return [...name].length > MAX_NAME ? "long" : null;
}
