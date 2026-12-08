// SPDX-License-Identifier: AGPL-3.0-or-later
// Finding clozes, `{{c1::answer}}` and `{{c1::answer::hint}}`, by the core's
// rule (`crates/kata-render/src/cloze.rs`): both read `cloze-cases.json`, so
// they agree. Only ASCII decides where a cloze is, so the core's byte
// positions and these UTF-16 ones mark the same places.

/** One cloze, by where its parts start. */
export interface Cloze {
  number: number;
  /** Its `{{c`. */
  from: number;
  /** Its answer, after `::`. */
  contentFrom: number;
  /** The last `::` inside it, where a hint starts, if any. */
  hintFrom: number | null;
  /** The `}}` that closes it. */
  closeFrom: number;
  /** Just after the close. */
  to: number;
}

const MAX_NUMBER = 65_535;
const BRACE = /[{}]/g;

/** If `{{c<n>::` with 1 <= n <= 65535 starts at `at`: where its answer starts and its number. */
function opener(text: string, at: number): { contentFrom: number; number: number } | null {
  if (!text.startsWith("{{c", at)) {
    return null;
  }
  let end = at + 3;
  while (end < text.length && text.charCodeAt(end) >= 48 && text.charCodeAt(end) <= 57) {
    end += 1;
  }
  const digits = text.slice(at + 3, end);
  // A number past the top reads as none, however many digits it has.
  const number = digits.length > 0 && digits.length <= 6 ? Number(digits) : 0;
  if (number < 1 || number > MAX_NUMBER || !text.startsWith("::", end)) {
    return null;
  }
  return { contentFrom: end + 2, number };
}

/** Every cloze in a field, in order. A later opener replaces one not yet closed; the last two of a run of `}` close it. */
export function scanClozes(text: string): Cloze[] {
  const found: Cloze[] = [];
  let open: { from: number; contentFrom: number; number: number } | null = null;
  let i = 0;
  while (i < text.length) {
    BRACE.lastIndex = i;
    const brace = BRACE.exec(text);
    if (!brace) {
      break;
    }
    i = brace.index;
    const start = opener(text, i);
    if (start) {
      open = { from: i, ...start };
      i = start.contentFrom;
    } else if (text[i] === "}" && text[i + 1] === "}") {
      let runEnd = i;
      while (text[runEnd] === "}") {
        runEnd += 1;
      }
      if (open) {
        const closeFrom = runEnd - 2;
        const hint = text.slice(open.contentFrom, closeFrom).lastIndexOf("::");
        found.push({ ...open, hintFrom: hint < 0 ? null : open.contentFrom + hint, closeFrom, to: runEnd });
        open = null;
      }
      i = runEnd;
    } else {
      i += 1;
    }
  }
  return found;
}

/** The cloze numbers a field asks, sorted, once each. */
export function clozeNumbers(text: string): number[] {
  return [...new Set(scanClozes(text).map((c) => c.number))].sort((a, b) => a - b);
}

/** What each cloze `n` hides, in order, its hint left out. */
export function clozeAnswers(text: string, n: number): string[] {
  return scanClozes(text)
    .filter((c) => c.number === n)
    .map((c) => text.slice(c.contentFrom, c.hintFrom ?? c.closeFrom));
}

/** The number a new cloze takes: one past the highest, or the highest again when `same`. */
export function nextClozeNumber(text: string, same: boolean): number {
  const highest = Math.max(0, ...clozeNumbers(text));
  return same ? Math.max(1, highest) : Math.min(MAX_NUMBER, highest + 1);
}
