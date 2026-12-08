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

/** `text` with case and the index's accents folded away. */
export function fold(text: string): string {
  let out = "";
  for (const c of text.normalize("NFD")) {
    if (!dropped(c.codePointAt(0) ?? 0)) {
      out += c;
    }
  }
  return out.normalize("NFC").toLowerCase();
}
