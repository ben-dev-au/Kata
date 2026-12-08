// SPDX-License-Identifier: AGPL-3.0-or-later
// Case and accents folded away as the core's search index folds them
// (`crates/kata-core/src/store/fold.rs`), for the made-up core only.

/**
 * Whether the index drops combining mark `code`: SQLite's own list, a few
 * marks between U+0300 and U+0331. Other marks (kana voicing, Indic vowel
 * signs) are letters of their words and stay.
 */
function dropped(code: number): boolean {
  if (code >= 0x300 && code <= 0x31f) {
    return (0x0802_9fdf & (1 << (code - 0x300))) !== 0;
  }
  if (code >= 0x320 && code <= 0x331) {
    return (0x0003_61f8 & (1 << (code - 0x320))) !== 0;
  }
  return false;
}

/** The letter the index folds a variant form to, for the few forms whose lower case is not that letter. */
const VARIANTS = new Map<string, string>([
  ["\u{B5}", "\u{3BC}"],
  ["\u{17F}", "s"],
  ["\u{1E9B}", "s"],
  ["\u{1E0}", "\u{1E1}"],
  ["\u{1E1}", "\u{1E1}"],
  ["\u{345}", "\u{3B9}"],
  ["\u{1FBE}", "\u{3B9}"],
  ["\u{3C2}", "\u{3C3}"],
  ["\u{3D0}", "\u{3B2}"],
  ["\u{3D1}", "\u{3B8}"],
  ["\u{3D5}", "\u{3C6}"],
  ["\u{3D6}", "\u{3C0}"],
  ["\u{3F0}", "\u{3BA}"],
  ["\u{3F1}", "\u{3C1}"],
  ["\u{3F5}", "\u{3B5}"],
]);

/** `c` lower-cased, when that is one character. */
function lower(c: string): string {
  const l = c.toLowerCase();
  return [...l].length === 1 ? l : c;
}

/** Whether `code` is in the blocks holding every Latin letter with marks (and the Angstrom sign). */
function latin(code: number): boolean {
  return (code >= 0xc0 && code <= 0x24f) || (code >= 0x1e00 && code <= 0x1eff) || code === 0x212b;
}

/**
 * `c` folded: lower-cased, and if it is a Latin letter whose every mark the
 * index drops (`é`), its letter alone. Others stay whole: `й` is a letter
 * of its own in Russian.
 */
function folded(c: string): string {
  const code = c.codePointAt(0) ?? 0;
  if (code < 0x80) {
    return c.toLowerCase();
  }
  if (dropped(code)) {
    return "";
  }
  const variant = VARIANTS.get(c);
  if (variant !== undefined) {
    return variant;
  }
  if (!latin(code)) {
    return lower(c);
  }
  const [base = "", ...marks] = [...c.normalize("NFD")];
  const allDropped = marks.length <= 3 && /^[A-Za-z]$/.test(base) && marks.every((m) => dropped(m.codePointAt(0) ?? 0));
  return marks.length > 0 && allDropped ? base.toLowerCase() : lower(c);
}

/** `text` with case and the index's accents folded away: `Café` and `café` both become `cafe`. */
export function fold(text: string): string {
  let out = "";
  for (const c of text) {
    out += folded(c);
  }
  return out;
}

/** The core's `sort_key`: every combining mark dropped and lower-cased, for ordering names (unlike `fold`, which drops only the index's marks). */
export function sortKey(text: string): string {
  return text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
}
