// SPDX-License-Identifier: AGPL-3.0-or-later
// Names in the core's order (`sort_key` in crates/kata-core/src/store/fold.rs):
// every combining mark dropped and lower-cased, then compared as UTF-8 bytes,
// as SQLite compares the key. Browse, the editor's deck menu and Home's name
// order all follow it, so the same decks come in the same order everywhere.

/** The core's `sort_key`: every combining mark dropped and lower-cased. */
export function sortKey(text: string): string {
  return text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
}

/** The core's `lower_text`, which tags are matched by: Greek's final sigma is σ, wherever it stands. */
export function lowerText(text: string): string {
  return text.toLowerCase().replaceAll("ς", "σ");
}

const encoder = new TextEncoder();

/** Negative when name `a` comes before `b` in the core's order, positive after, 0 for the same key. */
export function compareNames(a: string, b: string): number {
  const x = encoder.encode(sortKey(a));
  const y = encoder.encode(sortKey(b));
  for (let i = 0; i < Math.min(x.length, y.length); i += 1) {
    const d = (x[i] ?? 0) - (y[i] ?? 0);
    if (d !== 0) return d;
  }
  return x.length - y.length;
}
